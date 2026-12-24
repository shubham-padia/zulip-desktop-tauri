import {afterEach, expect, test, vi} from "vitest";

import {get_platform} from "./platform.ts";

afterEach(() => {
    vi.unstubAllGlobals();
});

test.each([
    [
        "macos",
        "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko)",
    ],
    [
        "windows",
        "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/143.0.0.0",
    ],
    [
        "linux",
        "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0",
    ],
])("the web view on %s says which system it is", (system, userAgent) => {
    vi.stubGlobal("navigator", {userAgent});

    expect(get_platform()).toBe(system);
});
