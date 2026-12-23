import {afterEach, beforeEach, expect, test, vi} from "vitest";

import {keep_open} from "./close.ts";
import {hide_website_navigation} from "./login_page.ts";
import {watch_sounds} from "./sounds.ts";
import {watch_user} from "./user.ts";

vi.mock("./close.ts");
vi.mock("./commands.ts");
vi.mock("./full_screen.ts");
vi.mock("./history.ts");
vi.mock("./login_page.ts");
vi.mock("./print.ts");
vi.mock("./shortcuts.ts");
vi.mock("./sounds.ts");
vi.mock("./user.ts");

const origin = "https://zulip.example.com";

beforeEach(() => {
    vi.resetModules();
    vi.clearAllMocks();
    vi.stubGlobal("page_origin", origin);
});

afterEach(() => {
    vi.unstubAllGlobals();
});

// Runs the script in a new page, and returns the page's window.
async function open_page(page: {origin: string; is_frame: boolean}): Promise<object> {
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
    expect(watch_sounds).toHaveBeenCalledOnce();
    expect(watch_user).toHaveBeenCalledOnce();
});

test("another site gets no bridge", async () => {
    const page = await open_page({origin: "https://login.example.org", is_frame: false});

    expect(page).not.toHaveProperty("electron_bridge");
    // But it can't take the page away from the app.
    expect(keep_open).toHaveBeenCalledOnce();
    // The user needs all of a page to log in on another site.
    expect(hide_website_navigation).not.toHaveBeenCalled();
    expect(watch_user).not.toHaveBeenCalled();
});

test("a frame gets nothing", async () => {
    expect(await open_page({origin, is_frame: true})).not.toHaveProperty("electron_bridge");
});
