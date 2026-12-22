import {beforeEach, expect, test, vi} from "vitest";

import * as commands from "./commands.ts";
import {PageNotifications} from "./notifications.ts";

vi.mock("./commands.ts");

const show_notification = vi.mocked(commands.show_notification);

beforeEach(() => {
    vi.clearAllMocks();
});

test("a notification reaches the app, and the web app gets its data back", () => {
    const notification = new PageNotifications().show(
        "Iago (to you)",
        {body: "Hello", tag: "12", icon: "/avatar.png"},
        vi.fn(),
    );

    expect(show_notification).toHaveBeenCalledWith(expect.any(Number), "Iago (to you)", "Hello");
    expect(notification).toMatchObject({
        title: "Iago (to you)",
        body: "Hello",
        tag: "12",
        icon: "/avatar.png",
    });
});

test("the web app can close its notification", () => {
    const notification = new PageNotifications().show("Title", {}, vi.fn());
    const [number] = show_notification.mock.lastCall!;

    notification.close();

    expect(commands.close_notification).toHaveBeenCalledWith(number);
});

test("only the notification that the user clicked hears of it", () => {
    const notifications = new PageNotifications();
    const on_first = vi.fn();
    const on_second = vi.fn();
    notifications.show("First", {}, on_first);
    const [first_number] = show_notification.mock.lastCall!;
    notifications.show("Second", {}, on_second);

    notifications.clicked(first_number);

    expect(on_first.mock.calls).toEqual([
        ["click", {}],
        ["close", {}],
    ]);
    expect(on_second).not.toHaveBeenCalled();
});

test("a notification closes only once", () => {
    const notifications = new PageNotifications();
    const dispatch = vi.fn();
    notifications.show("Title", {}, dispatch);
    const [number] = show_notification.mock.lastCall!;

    notifications.closed(number);
    notifications.closed(number);

    expect(dispatch.mock.calls).toEqual([["close", {}]]);
});
