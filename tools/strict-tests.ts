// Makes a test fail for a problem that nobody asked about. vitest runs this
// before each file with tests. The tests of zulip/zulip have the same checks.

import dns from "node:dns";
import {inspect} from "node:util";

import {type MockInstance, afterEach, beforeEach, expect, vi} from "vitest";

let unexpected_messages: string[] = [];
let console_replacements: MockInstance[] = [];
let hostnames: string[] = [];

function report_message(...values: unknown[]): void {
    unexpected_messages.push(values.map((value) => inspect(value)).join(" "));
}
console.error = report_message;
console.warn = report_message;

const original_spy_on = vi.spyOn.bind(vi);
Reflect.set(vi, "spyOn", (...values: Parameters<typeof original_spy_on>) => {
    const spy = original_spy_on(...values);
    if (values[0] === console) {
        console_replacements.push(spy);
    }
    return spy;
});

// All connections to a name use this.
Reflect.set(dns, "lookup", (hostname: string) => {
    hostnames.push(hostname);
    throw new Error(`A test cannot connect to ${hostname}.`);
});

beforeEach(() => {
    unexpected_messages = [];
    console_replacements = [];
    hostnames = [];
});

afterEach(() => {
    expect(hostnames, "servers on the internet that the test asked").toEqual([]);
    // A test that expects an error replaces console.error() itself.
    expect(unexpected_messages, "errors that the test did not expect").toEqual([]);
    for (const replacement of console_replacements) {
        expect(replacement, "a replacement for the console").toHaveBeenCalled();
    }
});
