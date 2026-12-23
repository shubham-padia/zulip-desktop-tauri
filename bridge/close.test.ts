// @vitest-environment jsdom
import {expect, test, vi} from "vitest";

import {keep_open} from "./close.ts";

test("a page stays when it closes itself", () => {
    const close = vi.fn();
    vi.stubGlobal("close", close);
    keep_open();
    window.close();

    expect(close).not.toHaveBeenCalled();
});
