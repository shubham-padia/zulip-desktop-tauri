// Collects the strings that users can see in translations/en.json, where Weblate
// finds the strings to translate.
//
//   node tools/extract-strings.ts            # update the file
//   node tools/extract-strings.ts --check    # fail if it is out of date

import fs from "node:fs";
import path from "node:path";
import process from "node:process";

import ts from "typescript";

const root = path.join(import.meta.dirname, "..");
const output_path = path.join(root, "translations/en.json");

function strings_in_typescript(code: string): string[] {
    const source = ts.createSourceFile("source.ts", code, ts.ScriptTarget.Latest);
    const strings: string[] = [];
    function visit(node: ts.Node): void {
        if (
            ts.isPropertyAssignment(node) &&
            ts.isIdentifier(node.name) &&
            node.name.text === "defaultMessage" &&
            ts.isStringLiteralLike(node.initializer)
        ) {
            strings.push(node.initializer.text);
        }
        ts.forEachChild(node, visit);
    }
    visit(source);
    return strings;
}

// See src-tauri/src/i18n.rs.
function strings_in_rust(code: string): string[] {
    const calls = code.matchAll(/\btr(?:_with)?\(\s*(?<literal>"(?:[^"\\]|\\[^])*")/gu);
    return Array.from(calls, ({groups}) => {
        // A backslash at the end of a line continues the string on the next.
        const literal = groups?.["literal"]?.replaceAll(/\\\n\s*/gu, "") ?? "";
        return String(JSON.parse(literal));
    });
}

function strings_in_files(pattern: string, strings_in: (code: string) => string[]): string[] {
    return fs
        .globSync(pattern, {cwd: root, exclude: ["**/*.test.ts"]})
        .flatMap((file_path) => strings_in(fs.readFileSync(path.join(root, file_path), "utf8")));
}

const strings = [
    ...strings_in_files("ui/**/*.ts", strings_in_typescript),
    ...strings_in_files("src-tauri/src/**/*.rs", strings_in_rust),
];
const sorted_strings = [...new Set(strings)].toSorted((a, b) => a.localeCompare(b, "en"));
const content = `${JSON.stringify(
    Object.fromEntries(sorted_strings.map((string) => [string, string])),
    null,
    4,
)}\n`;

if (!process.argv.includes("--check")) {
    fs.writeFileSync(output_path, content);
} else if (fs.readFileSync(output_path, "utf8") !== content) {
    console.error("translations/en.json is out of date. Run `node tools/extract-strings.ts`.");
    process.exitCode = 1;
}
