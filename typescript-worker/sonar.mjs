import { Linter } from 'eslint';
import parser from '@typescript-eslint/parser';
import { withSonarRules } from './sonar-rules.mjs';
import { language } from './syntax.mjs';

export function scanSonar(files, workspace, isolatedProcess) {
    return withSonarRules(files, workspace, isolatedProcess, sonarjs => scan(files, workspace, sonarjs));
}

function scan(files, workspace, sonarjs) {
    const linter = new Linter({ cwd: workspace.host.root, configType: 'flat' });
    const output = { violations: [], diagnostics: [] };
    const configByProgram = new Map();
    for (const file of files) {
        const result = scanFile(file, { workspace, linter, configByProgram, sonarjs });
        output.violations.push(...result.violations);
        output.diagnostics.push(...result.diagnostics);
    }
    return output;
}

function scanFile({ file, gaps }, { workspace, linter, configByProgram, sonarjs }) {
    if (gaps.length > 0) return { violations: [], diagnostics: [
        gap('sonar.typescript_parse', 'SonarJS skipped this file because its TypeScript source could not be parsed.', file)
    ] };
    const absolute = workspace.absolute(file);
    const program = workspace.ownerOf(file).project?.compilation?.program;
    const diagnostics = program ? [] : [gap('sonar.typescript_context_missing',
        'SonarJS ran only syntax rules because no usable TypeScript project configuration owns this file.', file)];
    if (!configByProgram.has(program)) configByProgram.set(program, config(program, sonarjs));
    try {
        const messages = linter.verify(workspace.host.readFile(absolute), configByProgram.get(program),
            { filename: absolute, allowInlineConfig: false });
        return { violations: messages.filter(isSonarRule).map(message => violation(file, message)),
            diagnostics: diagnostics.concat(messages.filter(message => !message.ruleId)
                .map(message => gap('sonar.typescript_parse', message.message, file))) };
    } catch (error) {
        const message = (error instanceof Error ? error.message : String(error)).split('\n', 1)[0];
        return { violations: [], diagnostics: diagnostics.concat(gap('sonar.typescript_failed', message, file)) };
    }
}

function isSonarRule(message) {
    return message.ruleId?.startsWith('sonarjs/');
}

function config(program, { plugin, recommended, syntaxOnly }) {
    return [{
        files: ['**/*.ts', '**/*.tsx'],
        linterOptions: { reportUnusedDisableDirectives: 'off' },
        languageOptions: { parser, parserOptions: { programs: program ? [program] : undefined } },
        plugins: { sonarjs: plugin },
        rules: program ? recommended : syntaxOnly
    }];
}

function gap(code, message, file) {
    return { code, message, file, language };
}

function violation(file, message) {
    const endsAtStartOfNextLine = message.endLine > message.line && message.endColumn === 1;
    return {
        rule: message.ruleId,
        message: message.message,
        severity: message.severity === 2 ? 'error' : 'warning',
        location: { file, startLine: message.line,
            endLine: endsAtStartOfNextLine ? message.endLine - 1 : message.endLine ?? message.line },
        startColumn: message.column,
        endColumn: endsAtStartOfNextLine ? undefined : message.endColumn
    };
}
