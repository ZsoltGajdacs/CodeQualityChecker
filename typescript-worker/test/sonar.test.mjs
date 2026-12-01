import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import test from 'node:test';

const worker = fileURLToPath(new URL('../worker.mjs', import.meta.url));

function fixture(t, files, configured) {
    const root = mkdtempSync(path.join(tmpdir(), 'cqc-sonar-'));
    t.after(() => rmSync(root, { recursive: true, force: true }));
    for (const [file, text] of Object.entries(files)) writeFileSync(path.join(root, file), text);
    writeFileSync(path.join(root, 'eslint.config.mjs'), 'throw new Error("Project ESLint config was executed");');
    const modules = configured ? [{ path: 'tsconfig.json' }] : [];
    if (configured) writeFileSync(path.join(root, 'tsconfig.json'), JSON.stringify({
        compilerOptions: { jsx: 'preserve', strict: true }
    }));
    return { root, files: Object.keys(files), selectedFiles: Object.keys(files), modules, schemaVersion: '2' };
}

function analyze(snapshot) {
    const result = spawnSync(process.execPath, [worker], {
        cwd: snapshot.root, input: JSON.stringify(snapshot), encoding: 'utf8'
    });
    assert.equal(result.status, 0, result.stderr);
    return JSON.parse(result.stdout);
}

test('local SonarJS analysis is opt-in and reports TSX violations without loading project ESLint config', t => {
    const input = fixture(t, {
        'Clean.ts': 'export const twice = (value: number) => value * 2;',
        'View.tsx': '/* eslint-disable sonarjs/no-identical-expressions */ export const View = (value: number) => value > value ? <p /> : null;'
    }, true);
    const regular = analyze(input);
    assert.equal(regular.sonar, undefined);
    const { sonar, ...facts } = analyze({ ...input, runSonar: true });
    assert.deepEqual(facts, regular);
    assert.deepEqual(sonar.diagnostics, []);
    assert.ok(sonar.violations.some(violation => violation.rule === 'sonarjs/no-identical-expressions'
        && violation.location.file === 'View.tsx' && violation.location.startLine === 1
        && violation.startColumn > 0 && violation.endColumn > violation.startColumn));
    assert.ok(sonar.violations.every(violation => violation.location.file !== 'Clean.ts'));
});

test('loose files get syntax rules with an explicit type-context gap, while invalid syntax preserves base facts', t => {
    const input = fixture(t, {
        'Loose.ts': 'export const same = (value: number) => value - value;',
        'Broken.ts': 'export function broken( {'
    }, false);
    const { sonar, ...facts } = analyze({ ...input, runSonar: true });
    assert.deepEqual(facts, analyze(input));
    assert.ok(sonar.violations.some(violation => violation.rule === 'sonarjs/no-identical-expressions'
        && violation.location.file === 'Loose.ts'));
    assert.ok(sonar.diagnostics.some(diagnostic => diagnostic.file === 'Loose.ts'));
    assert.ok(sonar.diagnostics.some(diagnostic => diagnostic.file === 'Broken.ts'));
});

test('type-aware rules resolve imports across the project while linting only the selected source', t => {
    const input = fixture(t, {
        'Entry.ts': [
            'import { isReady } from "./Helper";',
            'export function shouldRender() {',
            '    if (isReady()) return true;',
            '    return false;',
            '}'
        ].join('\n'),
        'Helper.ts': 'export async function isReady() { return true; } export const difference = (value: number) => value - value;'
    }, true);
    const { sonar } = analyze({ ...input, runSonar: true, selectedFiles: ['Entry.ts'] });
    assert.deepEqual(sonar.diagnostics, []);
    assert.ok(sonar.violations.some(violation => violation.rule === 'sonarjs/no-misused-promises'
        && violation.location.file === 'Entry.ts' && violation.location.startLine === 3));
    assert.ok(sonar.violations.every(violation => violation.location.file === 'Entry.ts'));
});
