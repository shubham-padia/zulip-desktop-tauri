import {beforeEach, expect, test, vi} from "vitest";

import {set_draw} from "../redraw.ts";

import {Answer} from "./answer.ts";

type Call = {resolve: (result: string) => void; reject: (error: unknown) => void};

let calls: Call[];
let answer: Answer<string>;
const draw = vi.fn<() => void>();

beforeEach(() => {
    calls = [];
    draw.mockReset();
    set_draw(draw);
    answer = new Answer(
        async () =>
            new Promise((resolve, reject) => {
                calls.push({resolve, reject});
            }),
    );
});

async function finish(call: number, result: string): Promise<void> {
    calls[call]!.resolve(result);
    await Promise.resolve();
}

test("a question is asked once", async () => {
    expect(answer.get("a")).toBeUndefined();
    answer.get("a");
    await finish(0, "first");

    await vi.waitFor(() => {
        expect(draw).toHaveBeenCalledOnce();
    });
    expect(answer.get("a")).toBe("first");
    expect(calls).toHaveLength(1);
});

test("an answer doesn't stay for another question", async () => {
    answer.get("a");
    await finish(0, "about a");
    await vi.waitFor(() => {
        expect(answer.get("a")).toBe("about a");
    });

    expect(answer.get("b")).toBeUndefined();
});

test("a late answer doesn't replace a newer one", async () => {
    answer.get("a");
    answer.get("b");
    await finish(1, "about b");
    await finish(0, "about a");

    await vi.waitFor(() => {
        expect(answer.get("b")).toBe("about b");
    });
    expect(draw).toHaveBeenCalledOnce();
});

test("a late failure doesn't remove a newer answer", async () => {
    vi.spyOn(console, "error").mockReturnValue();
    answer.get("a");
    answer.get("b");
    await finish(1, "about b");
    calls[0]!.reject("failed");

    await vi.waitFor(() => {
        expect(console.error).toHaveBeenCalledOnce();
    });
    expect(answer.get("b")).toBe("about b");
    expect(calls).toHaveLength(2);
});

test("the last answer stays until the app has asked again", async () => {
    answer.get("a");
    await finish(0, "before");
    await vi.waitFor(() => {
        expect(answer.get("a")).toBe("before");
    });

    answer.ask_again();
    expect(answer.get("a")).toBe("before");
    await finish(1, "after");

    await vi.waitFor(() => {
        expect(answer.get("a")).toBe("after");
    });
});

test("a question that failed is asked again when the page is drawn again", async () => {
    const log_error = vi.spyOn(console, "error").mockReturnValue();
    answer.get("a");
    calls[0]!.reject("failed");
    await vi.waitFor(() => {
        expect(log_error).toHaveBeenCalledOnce();
    });
    expect(calls).toHaveLength(1);

    answer.get("a");
    await finish(1, "now");

    await vi.waitFor(() => {
        expect(answer.get("a")).toBe("now");
    });
});
