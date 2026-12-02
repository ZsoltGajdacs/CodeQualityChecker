import { Console } from 'node:console';
import { analyze, analyzeWithSonar } from './analysis.mjs';

// Analyzer dependency messages must leave stdout available for worker protocol data.
globalThis.console = new Console({ stdout: process.stderr, stderr: process.stderr });

export function analyzeRequest(snapshot, isolatedProcess) {
    return snapshot.runSonar === true ? analyzeWithSonar(snapshot, isolatedProcess) : analyze(snapshot);
}

export function errorMessage(error) {
    return error instanceof Error ? error.message : String(error);
}
