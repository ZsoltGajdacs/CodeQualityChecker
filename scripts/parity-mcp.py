#!/usr/bin/env python3
"""Compare two packaged CQC hosts over MCP stdio on shared public fixtures."""
import argparse
from contextlib import ExitStack
from datetime import datetime
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile


FIXTURES = Path(__file__).resolve().parents[1] / 'fixtures'
TOP_LEVEL_CASES = ('csharp-top-level', 'csharp-top-level-type-change', 'csharp-top-level-invalid')
CASES = ('mixed', 'csharp', 'csharp-shared', *TOP_LEVEL_CASES, 'java', 'typescript', 'maven-reactor', 'maven-generated')
TOOLS = ('inspect_project', 'check_code_quality', 'check_uncommitted_changes_quality',
         'check_test_quality', 'check_duplication', 'check_dependencies', 'check_hotspots', 'check_all')
PAGE_TOOL = 'get_report_page'


def load_package_smoke():
    spec = importlib.util.spec_from_file_location('cqc_package_smoke', Path(__file__).with_name('smoke-package.py'))
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


SMOKE = load_package_smoke()


def git(root, *arguments):
    env = dict(os.environ, GIT_CONFIG_GLOBAL=os.devnull, GIT_CONFIG_NOSYSTEM='1')
    subprocess.run(['/usr/bin/git', '-c', 'user.name=CQC Tests', '-c', 'user.email=tests@example.invalid',
                    '-c', 'commit.gpgsign=false', *arguments],
                   cwd=root, env=env, check=True, capture_output=True)


def copy_case(case, root):
    origin = case if case not in ('csharp', 'java') else f'mixed/{case}'
    if case in TOP_LEVEL_CASES:
        origin = 'csharp-top-level'
    ignored = shutil.ignore_patterns('bin', 'obj', 'target', 'node_modules', '.cqc', '.git')
    shutil.copytree(FIXTURES / origin, root, ignore=ignored)
    if case == 'mixed':
        shutil.copytree(FIXTURES / 'typescript', root / 'typescript', ignore=ignored)
    git(root, 'init', '--quiet')
    git(root, 'add', '-f', '.')
    git(root, 'commit', '-qm', 'Public parity fixture')
    if case == 'mixed':
        change_mixed_checkout(root)
    if case == 'csharp-shared':
        shared = root / 'Shared.cs'
        shared.write_text(shared.read_text(encoding='utf-8').replace('offset > 2', 'offset > 3')
                          .replace('12 + 3 * 4', '12 + 3 * 6')
                          .replace('value += 11;', 'value += 12;'), encoding='utf-8')
    if case in TOP_LEVEL_CASES:
        change_top_level_checkout(case, root)


def change_mixed_checkout(root):
    cs_file = 'csharp/Quality.Sample/Calculator.cs'
    java_file = 'java/src/main/java/demo/Calculator.java'
    for relative_path in (cs_file, java_file):
        source = root / relative_path
        source.write_text(source.read_text(encoding='utf-8').replace('return value + 1;', 'return value + 2;'),
                          encoding='utf-8')
    git(root, 'add', cs_file)
    (root / 'typescript/src/state/untracked.ts').write_text('export const twice = (n: number) => 2 * n;\n',
                                                            encoding='utf-8')


def change_top_level_checkout(case, root):
    program = root / 'First/Program.cs'
    source = program.read_text(encoding='utf-8')
    edits = {
        'csharp-top-level': [('args.Length > 0 ? 1 : 0', 'args.Length > 0 ? 2 : 0'), ('value += 3;', 'value += 4;')],
        'csharp-top-level-type-change': [('value > 0 ? value : 0', 'value > 0 ? value : 1')],
        'csharp-top-level-invalid': [('if (value == 1)', 'if (value == )'), ('value += 3;', 'value += 4;')],
    }
    for before, after in edits[case]:
        source = source.replace(before, after)
    program.write_text(source, encoding='utf-8')


def fingerprint_checkout(root):
    return {str(path.relative_to(root)): hashlib.sha256(path.read_bytes()).digest()
            for path in root.rglob('*') if path.is_file() and '.git' not in path.relative_to(root).parts}


def tool_catalog(session):
    session.request('initialize', {'protocolVersion': '2025-11-25', 'capabilities': {},
                                   'clientInfo': {'name': 'cqc-mcp-parity', 'version': '1'}})
    session.send({'jsonrpc': '2.0', 'method': 'notifications/initialized'})
    tools = []
    request = {}
    seen = set()
    while True:
        page = session.request('tools/list', request)
        tools.extend(page['tools'])
        cursor = page.get('nextCursor')
        if cursor is None:
            return sorted(tools, key=lambda tool: tool['name'])
        if cursor in seen:
            raise AssertionError('tools/list returned a repeated cursor')
        seen.add(cursor)
        request = {'cursor': cursor}


def compare_at(label, reference, candidate):
    if isinstance(reference, dict) and isinstance(candidate, dict):
        compare_fields(label, reference, candidate)
    elif isinstance(reference, list) and isinstance(candidate, list):
        compare_items(label, reference, candidate)
    elif reference != candidate or isinstance(reference, bool) != isinstance(candidate, bool):
        raise AssertionError(f'{label}: reference {repr(reference)[:300]}, candidate {repr(candidate)[:300]}')


def compare_fields(label, reference, candidate):
    if reference.keys() != candidate.keys():
        missing = sorted(reference.keys() - candidate.keys())
        extra = sorted(candidate.keys() - reference.keys())
        raise AssertionError(f'{label}: missing candidate fields {missing}, extra candidate fields {extra}')
    for key in sorted(reference):
        compare_at(f'{label}/{key}', reference[key], candidate[key])


def compare_items(label, reference, candidate):
    if len(reference) != len(candidate):
        raise AssertionError(f'{label}: reference length {len(reference)}, candidate length {len(candidate)}')
    for index, (left, right) in enumerate(zip(reference, candidate)):
        compare_at(f'{label}/{index}', left, right)


def call_tool(session, name, request):
    return session.request('tools/call', {'name': name, 'arguments': {'request': request}})


def normalize_summary(response, summary, report_id):
    if not isinstance(report_id, str) or not report_id:
        raise AssertionError('Report ID must be a non-empty string')
    seconds = re.sub(r'\.\d+(?=Z$|[+-]\d{2}:\d{2}$)', '', summary['expiresAt'])
    expiry = datetime.fromisoformat(seconds.removesuffix('Z') + '+00:00' if seconds.endswith('Z') else seconds)
    if expiry.tzinfo is None:
        raise AssertionError('Expiry must carry a time zone')
    normalized = dict(summary, reportId='<report ID>', expiresAt='<expiry>')
    template = f'Report {report_id};'
    content = [dict(block, text=block['text'].replace(template, 'Report <report ID>;'))
               if block.get('type') == 'text' else block for block in response['content']]
    return dict(response, structuredContent=normalized, content=content)


def report_pages(session, report_id, section, **filters):
    request = {'reportId': report_id, 'section': section, 'limit': 3, **filters}
    seen = set()
    while True:
        response = call_tool(session, PAGE_TOOL, request)
        page = SMOKE.structured(response)
        cursor = page.get('nextCursor')
        validate_page(page, report_id, section)
        remember_cursor(cursor, seen, section)
        normalized = dict(page, reportId='<report ID>')
        if cursor is not None:
            normalized['nextCursor'] = '<cursor>'
        yield dict(response, structuredContent=normalized)
        if cursor is None:
            return
        request['cursor'] = cursor


def validate_page(page, report_id, section):
    if (page['reportId'], page['section'], page['schemaVersion']) != (report_id, section, '3'):
        raise AssertionError(f'Malformed {section} page')


def remember_cursor(cursor, seen, section):
    if cursor is None:
        return
    if not isinstance(cursor, str) or not cursor:
        raise AssertionError(f'Invalid {section} cursor')
    if cursor in seen:
        raise AssertionError(f'Repeated {section} cursor')
    seen.add(cursor)


def reconstruct_raw(session, report_id):
    pages = [response['structuredContent'] for response in report_pages(session, report_id, 'raw')]
    total = pages[0]['total']
    raw = ''.join(raw_chunk(page, total) for page in pages).encode('utf-8')
    if len(raw) != total:
        raise AssertionError(f'Raw report announced {total} bytes and returned {len(raw)} bytes')
    return json.loads(raw)


def raw_chunk(page, total):
    if page['total'] != total:
        raise AssertionError('Raw report total changed between pages')
    if not page['rawChunk'] or page['items']:
        raise AssertionError('Malformed raw report page')
    return page['rawChunk']


def sections(summary):
    base = [('files', {}), ('modules', {}), ('diagnostics', {})]
    if summary['kind'] == 'inspection':
        base.append(('prerequisites', {}))
    else:
        base.extend((name, {}) for name in ('entities', 'findings', 'metrics'))
        base.extend(('findings', {'family': item['family']}) for item in summary['families'])
    if summary['diagnostics']:
        base.append(('diagnostics', {'diagnosticCode': summary['diagnostics'][0]['code']}))
    return base


def capture(session, name, arguments):
    response = call_tool(session, name, arguments)
    summary = SMOKE.structured(response)
    report_id = summary['reportId']
    if summary['schemaVersion'] != '3':
        raise AssertionError(f'{name} did not return a schema-v3 summary')
    return {
        'reply': normalize_summary(response, summary, report_id),
        'raw': reconstruct_raw(session, report_id),
        'sections': {section_label(section, filters): list(report_pages(session, report_id, section, **filters))
                     for section, filters in sections(summary)},
    }


def section_label(section, filters):
    suffix = ''.join(f'[{key}={value}]' for key, value in filters.items())
    return section + suffix


def run_case(sessions, case, root, tools):
    copy_case(case, root)
    before = fingerprint_checkout(root)
    for name in tools:
        arguments = {'projectRoot': str(root)}
        if name not in SMOKE.FIXED_REVIEW_TOOLS | {'check_hotspots'}:
            arguments['execute'] = False
        compare_tool(sessions, case, name, arguments)
    if case == 'mixed' and 'inspect_project' in tools:
        compare_inspection_scopes(sessions, root)
    if fingerprint_checkout(root) != before:
        raise AssertionError(f'{case}: source-only MCP calls modified the fixture checkout')
    print(f'PASS {case}: {len(tools)} source-only MCP tools and complete reports', flush=True)


def compare_tool(sessions, label, name, arguments):
    reference, candidate = [capture(session, name, arguments) for session in sessions]
    compare_at(f'{label}/{name}', reference, candidate)
    if name == 'check_uncommitted_changes_quality':
        verify_changed_fixture(label, candidate['raw'])


def verify_changed_fixture(label, report):
    checks = {
        'csharp-shared': verify_shared_csharp,
        'csharp-top-level': verify_top_level,
        'csharp-top-level-type-change': verify_top_level_type_change,
        'csharp-top-level-invalid': verify_invalid_top_level,
    }
    if label in checks:
        checks[label](report)


def verify_top_level(report):
    results = {family['family']: family for family in report['results']}
    code = results['code']
    if (code['status'], code['scoredFileCount']) != ('complete', 1):
        raise AssertionError('The changed entry-point file must receive one static complexity score')
    complexities = sorted(finding['message'].split()[2] for finding in code['findings'])
    if complexities != ['2', '3']:
        raise AssertionError(f'Expected two touched executable complexity findings, got {complexities}')
    verify_top_level_clone(results['duplication'])


def verify_top_level_clone(duplication):
    if duplication['status'] != 'complete':
        raise AssertionError('The valid entry point must allow duplication scoring')
    verify_local_function_clone(duplication['findings'])


def verify_local_function_clone(findings):
    if len(findings) != 1:
        raise AssertionError('Only the independent local functions should form a duplicate group')
    clone = findings[0]
    sites = {(location['file'], location['startLine']) for location in clone['locations']}
    if sites != {('First/Program.cs', 8), ('Second/Program.cs', 8)}:
        raise AssertionError(f'Expected the two local function sources in the clone group, got {sites}')


def verify_top_level_type_change(report):
    results = {family['family']: family for family in report['results']}
    code = results['code']
    if (code['status'], code['scoredFileCount'], len(code['findings'])) != ('complete', 1, 1):
        raise AssertionError('The type-only change should have one complexity finding')
    if '.Fallback(' not in code['findings'][0]['message']:
        raise AssertionError('The type-only change must select the authored class method')
    if results['duplication']['status'] != 'complete':
        raise AssertionError('The unchanged entry point must not prevent duplication scores')


def verify_invalid_top_level(report):
    results = {family['family']: family for family in report['results']}
    duplication = results['duplication']
    if (results['code']['status'], duplication['status']) != ('incomplete', 'incomplete'):
        raise AssertionError('A malformed entry point must leave the affected structural assessments incomplete')
    verify_local_function_clone(duplication['findings'])
    diagnostics = {(item['code'], item.get('file')) for item in report['diagnostics']}
    if ('csharp.parse', 'First/Program.cs') not in diagnostics:
        raise AssertionError('The malformed entry point must retain its scoped parser diagnostic')


def verify_shared_csharp(report):
    results = {family['family']: family for family in report['results']}
    code = results['code']
    if (code['status'], code['scoredFileCount']) != ('complete', 1):
        raise AssertionError('The changed shared file must receive one static complexity score')
    duplication = results['duplication']
    if (duplication['status'], len(duplication['findings'])) != ('complete', 2):
        raise AssertionError('The shared method and initializer must each produce one duplicate group')
    verify_shared_clone_groups(duplication['findings'])


def verify_shared_clone_groups(groups):
    expected_kinds = {'with 2 methods', 'with 2 executable bodies'}
    observed_kinds = {group['message'].split(';', 1)[0].split('group ', 1)[1] for group in groups}
    if observed_kinds != expected_kinds:
        raise AssertionError(f'Unexpected clone groups {observed_kinds}')
    for group in groups:
        verify_shared_clone_origins(group)


def verify_shared_clone_origins(group):
    observed = (len(group['entityIds']), {location['file'] for location in group['locations']})
    if observed != (2, {'Shared.cs', 'First/Independent.cs'}):
        raise AssertionError('The clone group must retain both shared project origins and two authored bodies')


def compare_inspection_scopes(sessions, root):
    inspection = {'projectRoot': str(root), 'execute': False}
    selected = dict(inspection, scope='paths', paths=['csharp/Quality.Sample'])
    changed = dict(inspection, scope='changed')
    compare_tool(sessions, 'mixed/paths', 'inspect_project', selected)
    compare_tool(sessions, 'mixed/changed', 'inspect_project', changed)


def compare_catalogs(sessions, selected_tools):
    selected = set(selected_tools or TOOLS) | {PAGE_TOOL}
    if not selected_tools:
        selected |= SMOKE.ACTIVE_REVIEW_TOOLS
    catalogs = [tool_catalog(session) for session in sessions]
    validate_catalog('reference', catalogs[0], selected)
    validate_catalog('candidate', catalogs[1], selected)
    if selected_tools:
        catalogs = [select_tools(catalog, selected) for catalog in catalogs]
    compare_at('tools/list', *catalogs)


def validate_catalog(label, catalog, selected):
    names = [tool['name'] for tool in catalog]
    missing = selected - set(names)
    if len(names) != len(set(names)) or missing:
        raise AssertionError(f'{label} tool catalog missing {sorted(missing)} or contains duplicates')


def select_tools(catalog, selected):
    return [tool for tool in catalog if tool['name'] in selected]


def open_session(stack, package):
    session = SMOKE.McpSession(package.resolve())
    stack.callback(session.close)
    return session


def run(arguments):
    selected_tools = ['inspect_project'] if arguments.inspection_slice else arguments.tool
    with ExitStack() as stack:
        directory = Path(stack.enter_context(tempfile.TemporaryDirectory(prefix='cqc-mcp-parity-'))).resolve()
        sessions = [open_session(stack, package) for package in (arguments.reference, arguments.candidate)]
        compare_catalogs(sessions, selected_tools)
        for case in dict.fromkeys(arguments.case or CASES):
            run_case(sessions, case, directory / case, selected_tools or TOOLS)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('reference', type=Path, help='Directory containing the reference cqc package')
    parser.add_argument('candidate', type=Path, help='Directory containing the candidate cqc package')
    parser.add_argument('--case', action='append', choices=CASES, help='Run only the selected fixture cases')
    selection = parser.add_mutually_exclusive_group()
    selection.add_argument('--tool', action='append', choices=TOOLS, help='Compare only selected tools and report paging')
    selection.add_argument('--inspection-slice', action='store_true',
                           help='Compare inspection and report paging for the staged Rust host')
    try:
        run(parser.parse_args())
    except (AssertionError, KeyError, OSError, ValueError, subprocess.CalledProcessError) as error:
        print(f'Parity check failed: {error}', file=sys.stderr)
        return 1
    return 0


if __name__ == '__main__':
    sys.exit(main())
