import {beforeEach, expect, test, vi} from "vitest";

import * as commands from "./commands.ts";
import {create_electron_bridge} from "./electron_bridge.ts";

vi.mock("./commands.ts");

const report_page_event = vi.mocked(commands.report_page_event);

beforeEach(() => {
    report_page_event.mockClear();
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
