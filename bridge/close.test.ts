// @vitest-environment jsdom
import {expect, test, vi} from "vitest";

import {keep_open} from "./close.ts";

test("a page stays when it closes itself", () => {
    const close = vi.fn();
    vi.stubGlobal("close", close);
    keep_open();
    window.close();

    expect(close).not.toHaveBeenCalled();

    // A page can still use the name for something else.
    const own_close = vi.fn();
    Reflect.set(window, "close", own_close);
    window.close();
    expect(own_close).toHaveBeenCalledOnce();
});
