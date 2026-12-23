import {afterEach, beforeEach, expect, test, vi} from "vitest";

import {keep_open} from "./close.ts";
import * as commands from "./commands.ts";
import {replace_dialogs} from "./dialogs.ts";
import {watch_picture_drags} from "./dragged_picture.ts";
import {keep_clipboard} from "./empty_copy.ts";
import {watch_full_screen} from "./full_screen.ts";
import {watch_history} from "./history.ts";
import {hide_website_navigation} from "./login_page.ts";
import {listen_for_menu_keys} from "./menu_keys.ts";
import {watch_new_window_clicks} from "./new_window.ts";
import {watch_pastes} from "./pasted_picture.ts";
import {replace_print} from "./print.ts";
import {listen_for_shortcuts} from "./shortcuts.ts";
import * as sounds from "./sounds.ts";
import {watch_user} from "./user.ts";

vi.mock("./close.ts");
vi.mock("./commands.ts");
vi.mock("./dialogs.ts");
vi.mock("./dragged_picture.ts");
vi.mock("./empty_copy.ts");
vi.mock("./full_screen.ts");
vi.mock("./history.ts");
vi.mock("./login_page.ts");
vi.mock("./menu_keys.ts");
vi.mock("./new_window.ts");
vi.mock("./pasted_picture.ts");
vi.mock("./print.ts");
vi.mock("./shortcuts.ts");
vi.mock("./sounds.ts");
vi.mock("./user.ts");

const origin = "https://zulip.example.com";

const user_agents = {
    linux: "Mozilla/5.0 (X11; Linux x86_64)",
    macos: "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)",
    windows: "Mozilla/5.0 (Windows NT 10.0; Win64; x64)",
};

beforeEach(() => {
    vi.resetModules();
    vi.clearAllMocks();
    vi.stubGlobal("page_origin", origin);
});

afterEach(() => {
    vi.unstubAllGlobals();
});

// Runs the script in a new page, and returns the page's window.
async function open_page(page: {
    origin: string;
    is_frame: boolean;
    system?: keyof typeof user_agents;
}): Promise<{top: object; Notification?: typeof Notification}> {
    vi.stubGlobal("navigator", {userAgent: user_agents[page.system ?? "linux"]});
    const page_window = {location: {origin: page.origin}, top: {}};
    if (!page.is_frame) {
        page_window.top = page_window;
    }
    vi.stubGlobal("window", page_window);
    await import("./main.ts");
    return page_window;
}

test("the page of the organization gets the bridge", async () => {
    expect(await open_page({origin, is_frame: false})).toHaveProperty("electron_bridge");
    expect(hide_website_navigation).toHaveBeenCalledOnce();
    expect(sounds.watch_sounds).toHaveBeenCalledOnce();
    expect(watch_user).toHaveBeenCalledOnce();
    expect(watch_full_screen).toHaveBeenCalledOnce();
    expect(watch_history).toHaveBeenCalledOnce();
});

test.each([
    ["linux", {new_windows: [[false]], pastes: 1, dialogs: 0, print: 1}],
    ["macos", {new_windows: [[true]], pastes: 0, dialogs: 1, print: 1}],
    ["windows", {new_windows: [], pastes: 0, dialogs: 0, print: 0}],
] as const)("the page gets what the web view of %s lacks", async (system, calls) => {
    await open_page({origin, is_frame: false, system});

    // macOS has another key for this.
    expect(vi.mocked(watch_new_window_clicks).mock.calls).toEqual(calls.new_windows);
    expect(watch_pastes).toHaveBeenCalledTimes(calls.pastes);
    expect(watch_picture_drags).toHaveBeenCalledTimes(calls.pastes);
    expect(replace_dialogs).toHaveBeenCalledTimes(calls.dialogs);
    expect(replace_print).toHaveBeenCalledTimes(calls.print);
    expect(listen_for_shortcuts).toHaveBeenCalledExactlyOnceWith(system === "macos");
});

test("the app follows the shortcuts of the menu from a page on Windows", async () => {
    await open_page({origin, is_frame: false, system: "windows"});

    const [follow_menu_keys] = vi.mocked(listen_for_menu_keys).mock.calls[0]!;
    follow_menu_keys();

    expect(commands.report_page_event).toHaveBeenCalledExactlyOnceWith({
        type: "shortcut",
        shortcut: "menu_keys",
    });
});

test("another site only gets the dialogs on macOS", async () => {
    await open_page({origin: "https://login.example.org", is_frame: false, system: "macos"});

    expect(replace_dialogs).toHaveBeenCalledOnce();
    expect(replace_print).not.toHaveBeenCalled();
});

test("another site gets no bridge", async () => {
    const page = await open_page({origin: "https://login.example.org", is_frame: false});

    expect(page).not.toHaveProperty("electron_bridge");
    // But it can't take the page away from the app.
    expect(keep_open).toHaveBeenCalledOnce();
    expect(keep_clipboard).toHaveBeenCalledOnce();
    // The user needs all of a page to log in on another site.
    expect(hide_website_navigation).not.toHaveBeenCalled();
    expect(watch_user).not.toHaveBeenCalled();
});

test("a frame gets nothing", async () => {
    const frame = await open_page({origin, is_frame: true, system: "macos"});

    expect(frame).not.toHaveProperty("electron_bridge");
    expect(replace_dialogs).not.toHaveBeenCalled();
    expect(keep_open).not.toHaveBeenCalled();
});

test("the web app may always notify the user", async () => {
    const page = await open_page({origin, is_frame: false});

    expect(page.Notification!.permission).toBe("granted");
    expect(await page.Notification!.requestPermission()).toBe("granted");
});
