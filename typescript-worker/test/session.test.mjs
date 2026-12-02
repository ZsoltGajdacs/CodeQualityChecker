import assert from 'node:assert/strict';
import { spawn, spawnSync } from 'node:child_process';
import { once } from 'node:events';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { createInterface } from 'node:readline';
import { fileURLToPath } from 'node:url';
import test from 'node:test';

const worker = fileURLToPath(new URL('../worker.mjs', import.meta.url));
const session = fileURLToPath(new URL('../session.mjs', import.meta.url));

function fixture(t, file, source, options) {
    const root = mkdtempSync(path.join(tmpdir(), 'cqc-session-'));
    t.after(() => rmSync(root, { recursive: true, force: true }));
    writeFileSync(path.join(root, file), source);
    writeFileSync(path.join(root, 'tsconfig.json'), '{"compilerOptions":{"strict":true,"jsx":"preserve"}}');
    return {
        root, files: [file], selectedFiles: [file], modules: [{ path: 'tsconfig.json' }],
        schemaVersion: '2', ...options
    };
}

function analyze(snapshot) {
    const result = spawnSync(process.execPath, [worker], {
        cwd: snapshot.root, input: JSON.stringify(snapshot), encoding: 'utf8'
    });
    assert.equal(result.status, 0, result.stderr);
    return JSON.parse(result.stdout);
}

test('session requests match isolated active and passive checks across projects and changes', { timeout: 15000 }, async t => {
    const active = fixture(t, 'index.tsx', 'export const View = () => [<span />];', { runSonar: true });
    const passive = fixture(t, 'index.ts', 'export const twice = (n: number) => n * 2;', { sourceOnly: true });
    const child = spawn(process.execPath, [session]);
    const closed = once(child, 'close');
    t.after(() => child.kill());
    const lines = createInterface({ input: child.stdout })[Symbol.asyncIterator]();
    const stderr = [];
    child.stderr.setEncoding('utf8').on('data', chunk => stderr.push(chunk));
    const read = async () => JSON.parse((await lines.next()).value);
    const request = async snapshot => {
        child.stdin.write(JSON.stringify(snapshot) + '\n');
        return (await read()).facts;
    };

    assert.deepEqual(await read(), { protocol: 1 });
    const initial = await request(active);
    assert.deepEqual(initial, analyze(active));
    assert.ok(!initial.sonar.violations.some(({ rule }) => rule === 'sonarjs/jsx-key'));
    assert.deepEqual(await request(passive), analyze(passive));

    writeFileSync(path.join(active.root, 'package.json'), '{"dependencies":{"react":"18.0.0"}}');
    const changed = await request(active);
    assert.deepEqual(changed, analyze(active));
    assert.ok(changed.sonar.violations.some(({ rule }) => rule === 'sonarjs/jsx-key'));

    writeFileSync(path.join(active.root, 'package.json'), '{');
    assert.deepEqual(await request(active), analyze(active));

    writeFileSync(path.join(active.root, 'package.json'), '{"devDependencies":{"react":"detect"}}');
    child.stdin.write(JSON.stringify(active) + '\n');
    assert.deepEqual(await read(), { oneShot: true });
    assert.deepEqual(await request(passive), analyze(passive));

    child.stdin.end();
    assert.deepEqual(await closed, [0, null]);
    assert.match(stderr.join(''), /Error parsing file .*package\.json/);
});
