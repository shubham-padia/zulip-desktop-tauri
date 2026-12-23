// @vitest-environment jsdom
import {afterEach, expect, test, vi} from "vitest";

import * as commands from "./commands.ts";
import {watch_history} from "./history.ts";

vi.mock("./commands.ts");

afterEach(() => {
    vi.unstubAllGlobals();
    vi.clearAllMocks();
});

test("the app hears when the user can go back", () => {
    const navigation = Object.assign(new EventTarget(), {canGoBack: false});
    vi.stubGlobal("navigation", navigation);

    watch_history();
    expect(commands.report_page_event).toHaveBeenLastCalledWith({
        type: "history",
        can_go_back: false,
    });
    navigation.canGoBack = true;
    navigation.dispatchEvent(new Event("currententrychange"));

    expect(commands.report_page_event).toHaveBeenLastCalledWith({
        type: "history",
        can_go_back: true,
    });

    // The length of the history would be wrong after going back.
    vi.mocked(commands.report_page_event).mockClear();
    window.dispatchEvent(new Event("hashchange"));
    expect(commands.report_page_event).not.toHaveBeenCalled();
});

test("an older web view is asked for the length of the history", () => {
    watch_history();
    expect(commands.report_page_event).toHaveBeenLastCalledWith({
        type: "history",
        can_go_back: false,
    });

    window.history.pushState(null, "", "#narrow");
    window.dispatchEvent(new Event("hashchange"));

    expect(commands.report_page_event).toHaveBeenLastCalledWith({
        type: "history",
        can_go_back: true,
    });
});
