import fs from 'node:fs';
import { createRequire } from 'node:module';
import path from 'node:path';
import parser from '@typescript-eslint/parser';

const sonarEntry = createRequire(import.meta.url).resolve('eslint-plugin-sonarjs');
const sonarDirectory = path.dirname(sonarEntry) + path.sep;

export function withSonarRules(files, workspace, isolatedProcess, scan) {
    const require = createRequire(import.meta.url);
    try {
        if (!isolatedProcess && requiresIsolation(files, workspace, require)) return null;
        const plugin = require(sonarEntry);
        const recommended = plugin.configs.recommended.rules;
        const syntaxOnly = Object.fromEntries(Object.entries(recommended).filter(([id]) =>
            plugin.rules[id.slice('sonarjs/'.length)].meta.docs.requiresTypeChecking === false));
        return scan({ plugin, recommended, syntaxOnly });
    } finally {
        parser.clearCaches();
        // SonarJS rules cache workspace manifests and findings in their CommonJS modules.
        // Reload these modules for each scan while keeping their parser and ESLint dependencies warm.
        for (const filename of Object.keys(require.cache)) {
            if (filename.startsWith(sonarDirectory)) delete require.cache[filename];
        }
    }
}

function requiresIsolation(files, workspace, require) {
    try {
        const { getManifests } = require(path.join(sonarDirectory, 'helpers', 'package-json.js'));
        return files.filter(file => file.gaps.length === 0)
            .some(({ file }) => getManifests(path.dirname(workspace.absolute(file)), workspace.host.root, fs)
                .some(detectsReactVersion));
    } catch {
        // The one-shot scan reports its own diagnostics when manifest inspection fails.
        return true;
    }
}

function detectsReactVersion(manifest) {
    // SonarJS React version detection can load the project's React package.
    return manifest?.dependencies?.react === 'detect' || manifest?.devDependencies?.react === 'detect';
}
