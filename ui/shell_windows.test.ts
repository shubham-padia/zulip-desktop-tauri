// @vitest-environment jsdom
import {expect, test, vi} from "vitest";

import * as commands from "./commands.ts";
import {start_shell} from "./test_shell.ts";

vi.mock("./commands.ts");
vi.mock("./platform.ts", () => ({get_platform: () => "windows"}));

test("the app follows a shortcut of the menu", async () => {
    await start_shell();

    const event = new KeyboardEvent("keydown", {key: "F11", cancelable: true});
    Object.defineProperty(event, "keyCode", {value: 122});
    window.dispatchEvent(event);

    expect(commands.follow_menu_keys).toHaveBeenCalledOnce();
});
