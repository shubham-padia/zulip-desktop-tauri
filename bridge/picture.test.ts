// @vitest-environment jsdom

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
    const read_image = vi.fn().mockRejectedValue(new Error("Not an image"));
    vi.stubGlobal("createImageBitmap", read_image);

    for (const [name, fetch] of Object.entries(failures)) {
        vi.stubGlobal("fetch", fetch);
        expect(await load_picture("/avatar/5"), name).toBeNull();
    }
    // The page of an error can be a picture too.
    expect(read_image).toHaveBeenCalledOnce();
});

test("the app loads a picture that the page may not read", async () => {
    vi.spyOn(console, "warn").mockImplementation(() => undefined);
    const fetch = vi.fn().mockRejectedValue(new TypeError("Failed to fetch"));
    vi.stubGlobal("fetch", fetch);
    const url = "https://avatars.example.com/5.png";
    expect(await load_picture(url)).toEqual({url});

    fetch.mockRejectedValue(new DOMException("Too slow", "TimeoutError"));
    expect(await load_picture(url)).toBeNull();
});

test("the app gets the pixels in the size that it expects", async () => {
    const image = {};
    vi.stubGlobal("fetch", vi.fn().mockResolvedValue(new Response("picture")));
    vi.stubGlobal("createImageBitmap", vi.fn().mockResolvedValue(image));
    const drawImage = vi.fn();
    const getImageData = vi.fn((_x: number, _y: number, width: number, height: number) => ({
        data: new Uint8ClampedArray(width * height * 4).fill(7),
    }));
    const context = {drawImage, getImageData};
    const canvas = Object.assign(document.createElement("canvas"), {getContext: () => context});
    vi.spyOn(document, "createElement").mockReturnValue(canvas);

    const picture = await load_picture("/avatar/5");

    expect(canvas).toMatchObject({width: 96, height: 96});
    expect(drawImage).toHaveBeenCalledExactlyOnceWith(image, 0, 0, 96, 96);
    expect(picture).toEqual({pixels: Array.from({length: 96 * 96 * 4}, () => 7)});
});

test("a notification has no picture if the page can't draw", async () => {
    vi.stubGlobal("fetch", vi.fn().mockResolvedValue(new Response("picture")));
    vi.stubGlobal("createImageBitmap", vi.fn().mockResolvedValue({}));
    vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(null);

    expect(await load_picture("/avatar/5")).toBeNull();
});
