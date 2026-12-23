import fs from "node:fs";
import path from "node:path";

import {invoke} from "@tauri-apps/api/core";
import {beforeEach, describe, expect, test, vi} from "vitest";

import * as bridge_commands from "../bridge/commands.ts";

import * as shell_commands from "./commands.ts";

vi.mock("@tauri-apps/api/core");

const RUST_DIRECTORY = path.join(import.meta.dirname, "../src-tauri/src");

// Tauri itself gives these to a command.
const TYPES_FROM_TAURI = new Set(["AppHandle", "State", "Webview"]);

type Command = [name: string, call: (...values: never[]) => Promise<unknown>];

const shell_calls: Command[] = Object.entries(shell_commands);
const bridge_calls: Command[] = Object.entries(bridge_commands);

beforeEach(() => {
    vi.clearAllMocks();
});

// Returns what each command in Rust expects from a page. Nothing else notices a
// wrong name of an argument until a page uses the command.
function read_rust_commands(file_name: string): Map<string, Set<string>> {
    const source = fs.readFileSync(path.join(RUST_DIRECTORY, file_name), "utf8");
    const commands = new Map<string, Set<string>>();
    for (const [, name, parameters] of source.matchAll(
        /#\[tauri::command\][^{]*? fn (\w+)\(([^)]*)\)/g,
    )) {
        const names = new Set<string>();
        for (const [, parameter, type] of parameters!.matchAll(/(\w+): (\w+)/g)) {
            if (!TYPES_FROM_TAURI.has(type!)) {
                names.add(camel_case(parameter!));
            }
        }
        commands.set(name!, names);
    }
    return commands;
}

function camel_case(name: string): string {
    return name.replaceAll(/_(\w)/g, (_, letter: string) => letter.toUpperCase());
}

describe.each([
    {file_name: "commands.rs", calls: shell_calls},
    {file_name: "bridge.rs", calls: bridge_calls},
])("in $file_name", ({file_name, calls}) => {
    const rust_commands = read_rust_commands(file_name);

    test.each(calls)("%s has the arguments that its caller sends", async (name, call) => {
        const values = Array.from({length: call.length}, () => []);
        await Reflect.apply(call, undefined, values);

        expect(invoke).toHaveBeenCalledOnce();
        const [invoked_name, sent = {}] = vi.mocked(invoke).mock.lastCall!;
        expect(invoked_name).toBe(name);
        expect(new Set(Object.keys(sent))).toEqual(rust_commands.get(name));
    });

    test("there is no command without a caller", () => {
        expect(new Set(rust_commands.keys())).toEqual(new Set(calls.map(([name]) => name)));
    });
});
