import {beforeEach, expect, test, vi} from "vitest";

import * as commands from "./commands.ts";
import {receive_drop} from "./drops.ts";
import {create_electron_bridge} from "./electron_bridge.ts";
import * as pasted_picture from "./pasted_picture.ts";
import * as sounds from "./sounds.ts";

vi.mock("./commands.ts");
vi.mock("./drops.ts");
vi.mock("./pasted_picture.ts");
vi.mock("./sounds.ts");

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

test("the web app hears the events that it listens to", () => {
    const {on_event} = create_electron_bridge();
    const [on_message] = connect_page.mock.lastCall!;
    const on_logout = vi.fn();
    const on_show_shortcuts = vi.fn();
    on_event("logout", on_logout);
    on_event("show-keyboard-shortcuts", on_show_shortcuts);

    on_message({type: "event", name: "logout"});

    expect(on_logout).toHaveBeenCalledOnce();
    expect(on_show_shortcuts).not.toHaveBeenCalled();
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

test("the app mutes the sounds of new messages", () => {
    create_electron_bridge();
    const [on_message] = connect_page.mock.lastCall!;

    on_message({type: "sounds", are_muted: true});

    expect(sounds.mute_notification_sounds).toHaveBeenCalledExactlyOnceWith(true);
});

test("the web app hears what the user does with a notification", () => {
    const {new_notification} = create_electron_bridge();
    const [on_message] = connect_page.mock.lastCall!;
    const dispatch = vi.fn(() => true);
    new_notification("Clicked", {}, dispatch);
    const [clicked_number] = vi.mocked(commands.show_notification).mock.lastCall!;
    new_notification("Closed", {}, dispatch);
    const [closed_number] = vi.mocked(commands.show_notification).mock.lastCall!;

    on_message({type: "notification_clicked", number: clicked_number});
    expect(dispatch.mock.calls).toEqual([
        ["click", {}],
        ["close", {}],
    ]);

    dispatch.mockClear();
    on_message({type: "notification_closed", number: closed_number});
    expect(dispatch.mock.calls).toEqual([["close", {}]]);
});

test("the page gets the files that the user drops on it", () => {
    create_electron_bridge();
    const [on_message] = connect_page.mock.lastCall!;
    const message = {type: "files_dropped", key: "a-key", x: 0.5, y: 0.25} as const;

    on_message(message);

    expect(receive_drop).toHaveBeenCalledExactlyOnceWith("a-key", message);
});

test("the page gets the files that the user pastes", () => {
    create_electron_bridge();
    const [on_message] = connect_page.mock.lastCall!;

    on_message({type: "files_pasted", key: "a-key"});

    expect(pasted_picture.receive_pasted_files).toHaveBeenCalledExactlyOnceWith("a-key");
});

test("a login token comes from the clipboard", async () => {
    const wait_for_login_token = vi.mocked(commands.wait_for_login_token);
    wait_for_login_token.mockResolvedValue("a-token");
    const {decrypt_clipboard} = create_electron_bridge();

    const {version, key, pasted} = decrypt_clipboard(1);

    expect(version).toBe(1);
    expect(key).toHaveLength(32);
    expect(wait_for_login_token).toHaveBeenCalledExactlyOnceWith(key);
    expect(await pasted).toBe("a-token");
});

test("each login has its own key", () => {
    const {decrypt_clipboard} = create_electron_bridge();

    expect(decrypt_clipboard(1).key).not.toEqual(decrypt_clipboard(1).key);
});
