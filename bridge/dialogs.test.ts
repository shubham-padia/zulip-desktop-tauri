// @vitest-environment jsdom
/* eslint no-alert: "off" -- the test is about these */
import {expect, test, vi} from "vitest";

import {replace_dialogs} from "./dialogs.ts";

const requests: unknown[] = [];
let answer: string | undefined;

class FakeRequest {
    responseText = "";
    open(method: string, url: string, is_async: boolean): void {
        requests.push([method, url, is_async]);
    }
    send(body: string): void {
        if (answer === undefined) {
            throw new Error("NetworkError");
        }
        requests.push(JSON.parse(body));
        this.responseText = answer;
    }
}

test("a page waits for the answer of the user", () => {
    vi.stubGlobal("XMLHttpRequest", FakeRequest);
    replace_dialogs();

    answer = "true";
    expect(window.confirm("Leave?")).toBe(true);
    expect(requests).toEqual([
        ["POST", "zulip-dialog://localhost/", false],
        {type: "confirm", text: "Leave?"},
    ]);
    window.alert("Saved");
    expect(requests.at(-1)).toEqual({type: "alert", text: "Saved"});

    answer = "false";
    expect(window.confirm("Leave?")).toBe(false);
    answer = undefined;
    expect(window.confirm("Leave?")).toBe(false);
});
