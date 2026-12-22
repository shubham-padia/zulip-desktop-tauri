import {afterEach, expect, test, vi} from "vitest";

import {load_picture} from "./picture.ts";

afterEach(() => {
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
});

test("a notification has no picture if that can't be loaded", async () => {
    vi.spyOn(console, "warn").mockImplementation(() => undefined);
    const failures = {
        "no network": vi.fn().mockRejectedValue(new TypeError("Failed to fetch")),
        "no such file": vi.fn().mockResolvedValue(new Response("", {status: 404})),
        "no picture": vi.fn().mockResolvedValue(new Response("<html>")),
    };
    vi.stubGlobal("createImageBitmap", vi.fn().mockRejectedValue(new Error("Not an image")));

    for (const [name, fetch] of Object.entries(failures)) {
        vi.stubGlobal("fetch", fetch);
        expect(await load_picture("/avatar/5"), name).toBeUndefined();
    }
});
