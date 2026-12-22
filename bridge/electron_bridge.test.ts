import {beforeEach, expect, test, vi} from "vitest";

import * as commands from "./commands.ts";
import {create_electron_bridge} from "./electron_bridge.ts";

vi.mock("./commands.ts");

const connect_page = vi.mocked(commands.connect_page);
const report_page_event = vi.mocked(commands.report_page_event);

beforeEach(() => {
    vi.clearAllMocks();
});

test("the web app's events reach the app", () => {
    const {send_event} = create_electron_bridge();

    expect(send_event("total_unread_count", 3)).toBe(true);
    expect(send_event("realm_name", "Zulip")).toBe(true);
    expect(send_event("realm_icon_url", "/icon.png")).toBe(true);

    expect(report_page_event.mock.calls).toEqual([
        [{type: "unread_count", count: 3}],
        [{type: "name", name: "Zulip"}],
        [{type: "icon_url", url: "/icon.png"}],
    ]);
});

test("events that the app doesn't know are ignored", () => {
    const {send_event} = create_electron_bridge();

    // This is also what zulip-desktop says.
    expect(send_event("future_event", 3)).toBe(true);
    expect(send_event("total_unread_count", "3")).toBe(true);

    expect(report_page_event).not.toHaveBeenCalled();
});

test("the web app decides whether the user is idle until the app can tell", () => {
    const electron_bridge = create_electron_bridge();
    const [on_message] = connect_page.mock.lastCall!;
    expect(electron_bridge.get_idle_on_system).toBeUndefined();

    on_message({type: "activity", is_idle: true});
    expect(electron_bridge.get_idle_on_system!()).toBe(true);

    on_message({type: "activity", is_idle: false});
    expect(electron_bridge.get_idle_on_system!()).toBe(false);
});
