#!/usr/bin/env python3
"""Verify packaged MCP tools with only Git on PATH."""
import hashlib
import json
import os
from pathlib import Path
import queue
import shutil
import subprocess
import sys
import tempfile
import threading
from time import monotonic


STATIC_REVIEW_TOOLS = {
    'check_code_quality': 'repository',
    'check_uncommitted_changes_quality': 'changed',
}
ACTIVE_REVIEW_TOOLS = {f'{name}_active' for name in STATIC_REVIEW_TOOLS}
FIXED_REVIEW_TOOLS = set(STATIC_REVIEW_TOOLS) | ACTIVE_REVIEW_TOOLS
TYPESCRIPT_FIXTURE = Path(__file__).resolve().parents[1] / 'fixtures/typescript'


class McpSession:
    def __init__(self, package, server=None, *, environment=None, timeout=60):
        self.command_path = None
        self.timeout = timeout
        if environment is None:
            environment = {key: value for key, value in os.environ.items()
                           if not key.startswith(('JAVA_', 'JDK_', 'DOTNET_', 'NODE_', 'CQC_'))}
            self.command_path = tempfile.TemporaryDirectory(prefix='cqc-smoke-path-')
            (Path(self.command_path.name) / 'git').symlink_to('/usr/bin/git')
            environment['PATH'] = self.command_path.name
            environment['DOTNET_MULTILEVEL_LOOKUP'] = '0'
        command = [server['command'], *server.get('args', [])] if server else [str(package / 'cqc')]
        self.process = subprocess.Popen(command, stdin=subprocess.PIPE,
                                        stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                                        text=True, env=environment, cwd=package)
        self.responses = queue.Queue()
        self.errors = []
        threading.Thread(target=self._read, args=(self.process.stdout, self.responses.put), daemon=True).start()
        threading.Thread(target=self._read, args=(self.process.stderr, self.errors.append), daemon=True).start()
        self.sequence = 0

    @staticmethod
    def _read(stream, consume):
        with stream:
            for line in stream:
                consume(line)

    def request(self, method, params):
        self.sequence += 1
        self.send({'jsonrpc': '2.0', 'id': self.sequence, 'method': method, 'params': params})
        deadline = monotonic() + self.timeout
        while True:
            result = self._receive(deadline)
            if result.get('id') != self.sequence:
                continue
            if 'error' in result:
                raise AssertionError(result['error'])
            return result['result']

    def _receive(self, deadline):
        try:
            remaining = deadline - monotonic()
            if remaining <= 0:
                raise queue.Empty
            line = self.responses.get(timeout=remaining)
        except queue.Empty as error:
            raise AssertionError('MCP response timed out: ' + ''.join(self.errors)) from error
        assert len(line.encode('utf-8')) < 1024 * 1024, 'MCP message exceeded 1 MiB'
        return json.loads(line)

    def send(self, payload):
        self.process.stdin.write(json.dumps(payload) + '\n')
        self.process.stdin.flush()

    def close(self):
        self.process.stdin.close()
        try:
            self.process.wait(timeout=10)
        except subprocess.TimeoutExpired:
            self.process.kill()
            self.process.wait()
        if self.command_path is not None:
            self.command_path.cleanup()


def digest_sources(root):
    return {str(path.relative_to(root)): hashlib.sha256(path.read_bytes()).hexdigest()
            for path in root.rglob('*') if path.is_file()}


def initialize(session):
    session.request('initialize', {'protocolVersion': '2025-11-25', 'capabilities': {},
                                  'clientInfo': {'name': 'cqc-package-smoke', 'version': '1'}})
    session.send({'jsonrpc': '2.0', 'method': 'notifications/initialized'})
    tools = session.request('tools/list', {})['tools']
    expected = FIXED_REVIEW_TOOLS | {'inspect_project', 'check_test_quality',
                                    'check_duplication', 'check_dependencies', 'check_hotspots', 'check_all', 'get_report_page'}
    assert {tool['name'] for tool in tools} == expected
    for tool in tools:
        if tool['name'] in FIXED_REVIEW_TOOLS:
            request = tool['inputSchema']['properties']['request']
            assert set(request['properties']) == {'projectRoot', 'configPath', 'timeoutSeconds'}, tool
            assert request['required'] == ['projectRoot'] and request['additionalProperties'] is False, tool
    return [tool for tool in tools if tool['name'] not in ACTIVE_REVIEW_TOOLS | {'get_report_page'}]


def structured(response):
    assert not response.get('isError'), response
    size = len(json.dumps(response, separators=(',', ':')).encode('utf-8'))
    assert size <= 512 * 1024, 'Tool result exceeded 512 KiB'
    return response['structuredContent']


def retrieve_full(session, summary):
    assert summary['schemaVersion'] == '3', summary
    chunks = []
    cursor = None
    while True:
        request = {'reportId': summary['reportId'], 'section': 'raw'}
        if cursor is not None:
            request['cursor'] = cursor
        page = structured(session.request('tools/call', {
            'name': 'get_report_page', 'arguments': {'request': request}}))
        chunks.append(page['rawChunk'])
        cursor = page.get('nextCursor')
        if cursor is None:
            return json.loads(''.join(chunks))


def invoke(session, tool, root):
    assert '10 is the desired score.' in tool['description']
    request = {'projectRoot': str(root)}
    if tool['name'] not in FIXED_REVIEW_TOOLS | {'check_hotspots'}:
        request['execute'] = False
    response = session.request('tools/call', {'name': tool['name'], 'arguments': {'request': request}})
    summary = structured(response)
    verify_summary_schema(tool, summary)
    result = retrieve_full(session, summary)
    assert result['message'] == '10 is the desired score.'
    if tool['name'] in STATIC_REVIEW_TOOLS:
        verify_source_review(tool['name'], summary, result)
    if tool['name'] == 'check_all':
        verify_missing_coverage(summary)
    if tool['name'] == 'check_hotspots':
        verify_hotspots(summary, result)
    return result


def verify_missing_coverage(summary):
    code = next(family for family in summary['families'] if family['family'] == 'code')
    assert any(bucket['score'] is None for bucket in code['scores']), code


def verify_hotspots(summary, result):
    assert summary['hotspotHistory'] == result['hotspotHistory']
    assert [family['family'] for family in result['results']] == ['hotspots']
    assert any(entity['score'] == 10 for entity in result['results'][0]['entities'])


def verify_summary_schema(tool, summary):
    properties = tool['outputSchema']['properties']
    optional_fields = {
        'families': {'scores', 'scoredFileCount', 'unscoredFileCount'},
        'diagnostics': {'selectedCount', 'contextCount', 'projectWideCount', 'extensions'},
    }
    for section, optional in optional_fields.items():
        verify_summary_items(f"{tool['name']} {section}", properties[section]['items'], summary[section], optional)


def verify_summary_items(label, schema, items, optional):
    required = set(schema.get('required', []))
    assert optional <= schema['properties'].keys() - required, schema
    for index, item in enumerate(items):
        missing = required.difference(item)
        assert not missing, f"{label}/{index} missing required fields {sorted(missing)}"


def verify_source_review(tool, summary, result):
    expected_scope = STATIC_REVIEW_TOOLS[tool]
    assert summary['scope'] == result['scope'] == expected_scope
    assert summary['fileCount'] > 0, summary
    assert summary['analysisNote'] == f'Running `{tool}_active` may reveal additional findings.'
    assert {family['family'] for family in result['results']} == {'code', 'duplication', 'hotspots'}
    families = {family['family']: family for family in summary['families']}
    duplication = families['duplication']
    assert duplication['scores'], duplication
    verify_static_assessments(result)
    production = next(family for family in result['results'] if family['family'] == 'code')
    verify_source_production(families['code'], production)


def verify_source_production(code, production):
    assert 'scores' not in code, code
    assert code['staticComplexityScores'], code
    assert code['scoredFileCount'] > 0, code
    assert code['unscoredFileCount'] == 0, code
    assert production['scoredFileCount'] == code['scoredFileCount'], production
    assert all('score' not in entity and 'blockers' not in entity for entity in production['entities']), production


def initialize_git(root, *, track_sources=False):
    subprocess.run(['/usr/bin/git', 'init', '--quiet', str(root)], check=True, capture_output=True)
    if track_sources:
        subprocess.run(['/usr/bin/git', 'add', '-f', '--', '.'], cwd=root, check=True, capture_output=True)
    subprocess.run(['/usr/bin/git', '-c', 'user.name=CQC Tests', '-c', 'user.email=tests@example.invalid',
                    'commit', '--allow-empty', '-qm', 'fixture'], cwd=root, check=True, capture_output=True)


def verify_languages(result):
    entities = [entity for family in result['results'] for entity in family['entities']]
    assert any(entity['entityId'].startswith('java:') for entity in entities), result
    assert any(entity['entityId'].startswith('csharp:') for entity in entities), result
    verify_typescript(result)
    verify_standard_modules(result)
    verify_diagnostics(result)


def verify_standard_modules(result):
    dependencies = next(family for family in result['results'] if family['family'] == 'dependencies')
    classes = [entity for entity in dependencies['entities'] if entity['kind'] == 'class']
    assert classes, dependencies
    verify_unverified_java_contexts(classes)
    verify_platform_symbols(result)
    verify_static_assessments(result)


def verify_unverified_java_contexts(classes):
    java = [entity for entity in classes if entity['entityId'].startswith('java:')]
    assert java and all('context.unverified' in entity['blockers'] for entity in java), classes


def verify_static_assessments(result):
    production = next(family for family in result['results'] if family['family'] == 'code')
    assert production['entities'], production
    assert all(e['staticComplexity']['status'] == 'complete' for e in production['entities']), production


def verify_platform_symbols(result):
    unresolved = ('java.unresolved_type', 'java.unresolved_call')
    assert not any(d['code'] in unresolved for d in result['diagnostics']), result


def verify_diagnostics(result):
    diagnostics = result['diagnostics'] + [d for family in result['results'] for d in family['diagnostics']]
    assert not any('worker_' in d['code'] or d['code'] == 'analyzer_failed' for d in diagnostics), result


def copy_typescript_fixture(root):
    shutil.copytree(TYPESCRIPT_FIXTURE, root / 'typescript')


def verify_typescript(result):
    families = {family['family']: family for family in result['results']}
    assert any(finding['rule'] == 'code.complexity' and
               finding['locations'][0]['file'] == 'typescript/src/ui/App.tsx'
               for finding in families['code']['findings']), families['code']
    verify_typescript_dependencies(families['dependencies'])
    verify_typescript_duplication(families['code'], families['duplication'])


def verify_typescript_duplication(code, duplication):
    module_files = {'typescript/src/modules/archiveRoutes.ts', 'typescript/src/modules/warehouseClearance.tsx'}
    verify_typescript_module_metrics(code, duplication, module_files)
    groups = [finding['locations'] for finding in duplication['findings'] if finding['rule'] == 'duplication.group']
    assert all(location['file'] not in module_files for locations in groups for location in locations), groups
    expected_clone = {('typescript/src/state/cloneLeft.ts', 1, 7), ('typescript/src/state/cloneRight.ts', 1, 7)}
    assert any({(location['file'], location['startLine'], location['endLine']) for location in locations} == expected_clone
               for locations in groups), groups


def verify_typescript_module_metrics(code, duplication, module_files):
    code_by_id = {entity['entityId']: entity for entity in code['entities']}
    duplication_by_id = {entity['entityId']: entity for entity in duplication['entities']}
    for file in sorted(module_files):
        module_id = f'typescript:{file}'
        complexity = code_by_id[module_id]['staticComplexity']
        assert complexity['status'] == 'complete', complexity
        assert code_by_id[module_id]['metrics'][f'executable:{module_id}#!module:complexity'] == 1
        assert duplication_by_id[module_id]['metrics']['eligibleExecutables'] == 0, duplication_by_id[module_id]


def verify_typescript_dependencies(dependencies):
    modules = [entity for entity in dependencies['entities'] if entity['entityId'].startswith('typescript:')]
    assert modules and all(module['status'] == 'complete' for module in modules), dependencies
    assert any(finding['rule'] == 'dependencies.cycle' and
               any(entity.startswith('typescript:') for entity in finding['entityIds'])
               for finding in dependencies['findings']), dependencies


def verify_sonar(session, root):
    root.mkdir()
    (root / 'Example.cs').write_text('public class Example { public bool Check(bool value) => value == true; }\n')
    (root / 'example.tsx').write_text('export const same = (value: number) => value - value;\n')
    (root / 'tsconfig.json').write_text('{"compilerOptions":{"strict":true,"jsx":"preserve"}}\n')
    initialize_git(root, track_sources=True)
    request = {'request': {'projectRoot': str(root)}}
    clean = structured(session.request('tools/call', {
        'name': 'check_uncommitted_changes_quality_active', 'arguments': request}))
    assert clean['scope'] == 'changed' and clean['fileCount'] == 0 and not clean['families'], clean
    (root / 'added.tsx').write_text('export const again = (value: number) => value - value;\n')
    rule = 'sonarjs/no-identical-expressions'
    verify_sonar_scope(session, request, 'check_code_quality_active',
                       {('S1125', 'Example.cs'), (rule, 'example.tsx'), (rule, 'added.tsx')})
    verify_sonar_scope(session, request, 'check_uncommitted_changes_quality_active',
                       {(rule, 'added.tsx')})


def verify_sonar_scope(session, request, tool, expected):
    summary = structured(session.request('tools/call', {'name': tool, 'arguments': request}))
    scope = STATIC_REVIEW_TOOLS[tool.removesuffix('_active')]
    assert summary['scope'] == scope and 'analysisNote' not in summary, summary
    family = next(item for item in summary['families'] if item['family'] == 'sonar')
    raw = retrieve_full(session, summary)
    findings = next(item['findings'] for item in raw['results'] if item['family'] == 'sonar')
    assert family['findingCount'] == len(findings)
    page = structured(session.request('tools/call', {'name': 'get_report_page', 'arguments': {'request': {
        'reportId': summary['reportId'], 'section': 'findings', 'family': 'sonar',
    }}}))
    for collection in (findings, page['items']):
        verify_sonar_findings(collection, expected)
        if scope == 'changed':
            assert {item['locations'][0]['file'] for item in collection} == {'added.tsx'}, collection


def verify_sonar_findings(findings, expected):
    actual = {(item['rule'], item['locations'][0]['file']) for item in findings
              if item['deduction'] == 0 and item['severity'] and item['locations'][0]['startLine'] == 1}
    assert expected <= actual, findings


def run(package):
    with tempfile.TemporaryDirectory(prefix='cqc-package-smoke-') as directory:
        root = Path(directory)
        (root / 'Example.java').write_text('package sample; import java.sql.Connection; import java.sql.SQLException; import java.net.http.HttpClient; '
                                          'public class Example { public int add(int a, int b) { return a + b; } '
                                          'public boolean ready(Connection connection) throws SQLException { return !connection.isClosed(); } '
                                          'public HttpClient client() { return HttpClient.newHttpClient(); } }\n')
        (root / 'Example.cs').write_text('using System.Data.Common; namespace Sample; public class Example { '
                                        'public DbConnection? Connection { get; set; } '
                                        'public int Add(int a, int b) { return a + b; } }\n')
        copy_typescript_fixture(root)
        initialize_git(root)
        original = digest_sources(root)
        session = McpSession(package)
        try:
            for tool in initialize(session):
                result = invoke(session, tool, root)
                if tool['name'] == 'check_all':
                    verify_languages(result)
            assert digest_sources(root) == original, 'Analysis-only changed fixture files'
            verify_sonar(session, root / 'sonar')
        finally:
            session.close()
    print('PASS: eleven packaged MCP tools, bounded reports, and bundled Java, C#, TypeScript, and Sonar analysis.')


if __name__ == '__main__':
    run(Path(sys.argv[1]).resolve())
