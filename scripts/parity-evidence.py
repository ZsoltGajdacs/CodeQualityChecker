#!/usr/bin/env python3
"""Compare packaged CQC execution and sticky evidence through real public fixtures."""

import argparse
from contextlib import ExitStack
import importlib.util
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import zipfile


def load_parity_helpers():
    path = Path(__file__).with_name('parity-mcp.py')
    spec = importlib.util.spec_from_file_location('cqc_mcp_parity', path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


PARITY = load_parity_helpers()
FIXTURES = {
    'csharp': ('csharp-references.json', '2', 'Quality.Sample/Calculator.cs'),
    'java': ('java-contexts.json', '3', 'src/main/java/demo/Calculator.java'),
}
ARCHIVE = Path('.cqc/evidence-v1.zip')
PROJECT_CONFIG = Path('.cqc/config.json')
INVALID_EVIDENCE = {'execution_failed', 'coverage_invalid', 'evidence_invalid', 'coverage.identity_stale',
                    'metadata-stale', 'metadata-unreadable'}


def cached_report(session, root, timeout):
    return PARITY.capture(session, 'check_all', {
        'projectRoot': str(root),
        'timeoutSeconds': timeout,
    })


def active_report(session, tool, root, timeout):
    return PARITY.capture(session, tool, {'projectRoot': str(root), 'timeoutSeconds': timeout})


def assert_usable_coverage(case, label, captured):
    raw = captured['raw']
    invalid = [item for item in raw['diagnostics'] if item['code'] in INVALID_EVIDENCE]
    if invalid:
        raise AssertionError(f'{case}/{label}: incompatible or failed evidence: {invalid}')
    if not scored_coverage(raw):
        raise AssertionError(f'{case}/{label}: no methods have verified coverage metrics')


def scored_coverage(raw):
    family = next(item for item in raw['results'] if item['family'] == 'code')
    return [value for entity in family['entities'] for key, value in entity['metrics'].items()
            if key.endswith(':coverage') and value is not None]


def read_bundle(case, root, latest_report):
    name, reference_schema, _ = FIXTURES[case]
    path = root / ARCHIVE
    if not path.is_file():
        raise AssertionError(f'{case}: execution did not publish {ARCHIVE}')
    with zipfile.ZipFile(path) as archive:
        if sorted(archive.namelist()) != sorted((name, 'coverage.json')):
            raise AssertionError(f'{case}: unexpected evidence entries {archive.namelist()}')
        values = {entry: json.loads(archive.read(entry)) for entry in archive.namelist()}
    coverage = values['coverage.json']
    if coverage['schemaVersion'] != '2' or not coverage['successful']:
        raise AssertionError(f'{case}: evidence must be successful and use coverage schema 2')
    raw = latest_report['raw']
    for key in ('sourceFingerprint', 'configurationFingerprint'):
        PARITY.compare_at(f'{case}/published/{key}', raw[key], coverage[key])
    PARITY.compare_at(f'{case}/published/references/schemaVersion', reference_schema,
                      values[name]['schemaVersion'])
    PARITY.compare_at(f'{case}/published/references/sourceFingerprint', raw['sourceFingerprint'],
                      values[name]['sourceFingerprint'])
    identities = [method['methodId'] for method in coverage['methods']]
    if not identities or not all(item.startswith(case + ':') for item in identities):
        raise AssertionError(f'{case}: no valid language-specific coverage method identities')
    if len(identities) != len(set(identities)):
        raise AssertionError(f'{case}: coverage method identities repeated')
    return values


def tracked_sources(root):
    tracked = subprocess.check_output(['/usr/bin/git', 'ls-files', '-z', '--'], cwd=root)
    return {path: (root / os.fsdecode(path)).read_bytes() for path in tracked.split(b'\0') if path}


def cached_pair(sessions, case, label, root, timeout):
    archive = (root / ARCHIVE).read_bytes()
    configuration = (root / PROJECT_CONFIG).read_bytes()
    reference, candidate = [cached_report(session, root, timeout) for session in sessions]
    PARITY.compare_at(f'{case}/{label}', reference, candidate)
    assert_usable_coverage(case, label, reference)
    assert_unchanged_artifacts(case, label, root, archive, configuration)
    return reference


def assert_unchanged_artifacts(case, label, root, archive, configuration):
    if (root / ARCHIVE).read_bytes() != archive or (root / PROJECT_CONFIG).read_bytes() != configuration:
        raise AssertionError(f'{case}/{label}: cached analysis changed the evidence bundle or config')


def verify_stale(sessions, case, root, timeout, current):
    archive = (root / ARCHIVE).read_bytes()
    configuration = (root / PROJECT_CONFIG).read_bytes()
    _, _, source_path = FIXTURES[case]
    source = root / source_path
    with source.open('a', encoding='utf-8') as stream:
        stream.write('\n// Public evidence parity fixture source revision\n')
    before = tracked_sources(root)
    reference, candidate = [cached_report(session, root, timeout) for session in sessions]
    PARITY.compare_at(f'{case}/stale', reference, candidate)
    raw = reference['raw']
    if raw['sourceFingerprint'] == current['raw']['sourceFingerprint'] or scored_coverage(raw):
        raise AssertionError(f'{case}/stale: old evidence still scores the changed snapshot')
    if tracked_sources(root) != before:
        raise AssertionError(f'{case}/stale: cached analysis modified fixture sources')
    assert_unchanged_artifacts(case, 'stale', root, archive, configuration)


def retarget_csharp(root, framework):
    for file in root.rglob('*.csproj'):
        content = file.read_text(encoding='utf-8')
        content = re.sub(r'<TargetFramework>net10\.0</TargetFramework>',
                         f'<TargetFramework>{framework}</TargetFramework>', content)
        file.write_text(content, encoding='utf-8')
    PARITY.git(root, 'add', '-u')
    PARITY.git(root, 'commit', '--amend', '--no-edit', '-q')


def verify_active_changes(sessions, case, root, timeout):
    _, _, source_path = FIXTURES[case]
    path = root / source_path
    source = path.read_text(encoding='utf-8')
    original = 'return value + 1;'
    assert source.count(original) == 1, source_path
    path.write_text(source.replace(original, 'return 1 + value;'), encoding='utf-8')
    before = tracked_sources(root)
    tool = 'check_uncommitted_changes_quality_active'
    reference, candidate = [active_report(session, tool, root, timeout) for session in sessions]
    PARITY.compare_at(f'{case}/active changes', reference, candidate)
    assert_usable_coverage(case, 'active changes', candidate)
    assert candidate['raw']['scope'] == 'changed', candidate['raw']['scope']
    assert candidate['raw']['analyzedFiles'] == [source_path], candidate['raw']['analyzedFiles']
    assert tracked_sources(root) == before, f'{case}: active changes modified fixture source'


def verify_case(sessions, case, root, arguments):
    PARITY.copy_case(case, root)
    if case == 'csharp' and arguments.dotnet_framework:
        retarget_csharp(root, arguments.dotnet_framework)
    timeout = arguments.timeout_seconds
    before = tracked_sources(root)
    verify_clean_changes(sessions, root, timeout)
    print(f'{case}: executing reference host', flush=True)
    reference = active_report(sessions[0], 'check_code_quality_active', root, timeout)
    assert_usable_coverage(case, 'reference execution', reference)
    assert reference['raw']['scope'] == 'repository', reference['raw']['scope']
    first_bundle = read_bundle(case, root, reference)
    first_cached = cached_pair(sessions, case, 'reference evidence reused', root, timeout)

    print(f'{case}: executing candidate host', flush=True)
    candidate = active_report(sessions[1], 'check_code_quality_active', root, timeout)
    assert_usable_coverage(case, 'candidate execution', candidate)
    PARITY.compare_at(f'{case}/execution', reference, candidate)
    PARITY.compare_at(f'{case}/bundle', first_bundle, read_bundle(case, root, candidate))
    candidate_cached = cached_pair(sessions, case, 'candidate evidence reused', root, timeout)
    PARITY.compare_at(f'{case}/cached reports across publications', first_cached, candidate_cached)
    if tracked_sources(root) != before:
        raise AssertionError(f'{case}: execution changed fixture source or declared build inputs')
    verify_stale(sessions, case, root, timeout, candidate_cached)
    verify_active_changes(sessions, case, root, timeout)
    print(f'PASS {case}: active project and changes, published evidence, cached reuse, and stale inputs', flush=True)


def verify_clean_changes(sessions, root, timeout):
    tool = 'check_uncommitted_changes_quality_active'
    for session in sessions:
        summary = active_report(session, tool, root, timeout)['reply']['structuredContent']
        assert summary['scope'] == 'changed' and summary['fileCount'] == 0, summary
        assert not summary['families'] and not (root / ARCHIVE).exists(), summary


def run(arguments):
    environment = {key: value for key, value in os.environ.items() if not key.startswith('CQC_')}
    environment.setdefault('NuGetAudit', 'false')
    environment.setdefault('DOTNET_ROLL_FORWARD', 'Major')
    with ExitStack() as cleanup:
        sessions = []
        for package in (arguments.reference, arguments.candidate):
            session = PARITY.SMOKE.McpSession(package.resolve(), environment=environment,
                                            timeout=arguments.timeout_seconds + 20)
            cleanup.callback(session.close)
            sessions.append(session)
        PARITY.compare_catalogs(sessions, ['check_all', *sorted(PARITY.SMOKE.ACTIVE_REVIEW_TOOLS)])
        workspace = Path(cleanup.enter_context(tempfile.TemporaryDirectory(prefix='cqc-evidence-parity-'))).resolve()
        for case in dict.fromkeys(arguments.case or FIXTURES):
            verify_case(sessions, case, workspace / case, arguments)


def parse_arguments():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('reference', type=Path, help='Directory containing the .NET reference package')
    parser.add_argument('candidate', type=Path, help='Directory containing the candidate package')
    parser.add_argument('--case', action='append', choices=FIXTURES, help='Run only the selected execution fixtures')
    parser.add_argument('--timeout-seconds', type=int, default=300, help='Timeout for each MCP tool call')
    parser.add_argument('--dotnet-framework', help='Retarget only the copied C# fixture for the available SDK')
    arguments = parser.parse_args()
    if not 1 <= arguments.timeout_seconds <= 3600:
        parser.error('--timeout-seconds must be between 1 and 3600')
    if arguments.dotnet_framework and not re.fullmatch(r'net\d+\.\d+', arguments.dotnet_framework):
        parser.error('--dotnet-framework must be a .NET target such as net11.0')
    return arguments


if __name__ == '__main__':
    try:
        run(parse_arguments())
    except (AssertionError, KeyError, OSError, subprocess.CalledProcessError, zipfile.BadZipFile) as error:
        print(f'FAIL: {error}', file=sys.stderr)
        sys.exit(1)
