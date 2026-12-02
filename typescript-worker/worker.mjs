import { readFileSync } from 'node:fs';
import { analyzeRequest, errorMessage } from './worker-request.mjs';

try {
    const facts = await analyzeRequest(JSON.parse(readFileSync(0, 'utf8')), true);
    process.stdout.write(JSON.stringify(facts));
} catch (error) {
    process.stderr.write(errorMessage(error) + '\n');
    process.exitCode = 1;
}
