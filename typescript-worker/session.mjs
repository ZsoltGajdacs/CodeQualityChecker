import { once } from 'node:events';
import { createInterface } from 'node:readline';
import { analyzeRequest, errorMessage } from './worker-request.mjs';

async function writeFrame(reply) {
    if (!process.stdout.write(JSON.stringify(reply) + '\n')) {
        await once(process.stdout, 'drain');
    }
}

async function replyTo(line, startupDirectory) {
    try {
        const snapshot = JSON.parse(line);
        process.chdir(snapshot.root);
        const facts = await analyzeRequest(snapshot, false);
        return facts === null ? { oneShot: true } : { facts };
    } catch (error) {
        return { error: errorMessage(error) };
    } finally {
        process.chdir(startupDirectory);
    }
}

const startupDirectory = process.cwd();
const requests = createInterface({ input: process.stdin, crlfDelay: Infinity });
await writeFrame({ protocol: 1 });
for await (const line of requests) {
    await writeFrame(await replyTo(line, startupDirectory));
}
