// @vitest-environment jsdom
import {expect, test, vi} from "vitest";

import {watch_new_window_clicks} from "./new_window.ts";

// Ctrl and a click open the context menu there.
test("macOS uses the Command key for a new window", () => {
    const open = vi.spyOn(window, "open").mockReturnValue(null);
    watch_new_window_clicks(true);
    document.body.innerHTML = '<a href="#narrow">Link</a>';
    const link = document.querySelector("a")!;

    link.dispatchEvent(new MouseEvent("click", {bubbles: true, cancelable: true, ctrlKey: true}));
    expect(open).not.toHaveBeenCalled();
    link.dispatchEvent(new MouseEvent("click", {bubbles: true, cancelable: true, metaKey: true}));
    expect(open).toHaveBeenCalledOnce();
});
