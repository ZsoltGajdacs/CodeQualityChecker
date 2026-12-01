import { readFileSync } from 'node:fs';
import { analyze, analyzeWithSonar } from './analysis.mjs';

try {
    const snapshot = JSON.parse(readFileSync(0, 'utf8'));
    const facts = snapshot.runSonar === true ? await analyzeWithSonar(snapshot) : analyze(snapshot);
    process.stdout.write(JSON.stringify(facts));
} catch (error) {
    process.stderr.write(`${error instanceof Error ? error.message : String(error)}\n`);
    process.exitCode = 1;
}
