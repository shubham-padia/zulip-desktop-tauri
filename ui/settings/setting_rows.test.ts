// @vitest-environment jsdom
import {beforeAll, beforeEach, describe, expect, test, vi} from "vitest";

import type {Settings} from "../../generated/Settings.ts";
import * as commands from "../commands.ts";
import {example_snapshot} from "../example_state.ts";
import {type Platform, get_platform} from "../platform.ts";
import {start_shell, text} from "../test_shell.ts";

import {type SectionId, show_section} from "./settings_state.ts";

vi.mock("../commands.ts");
vi.mock("../platform.ts");

const example_settings = example_snapshot().settings.settings;
const SETTING_NAMES = Object.keys(example_settings).filter((name): name is keyof Settings =>
    Object.hasOwn(example_settings, name),
);

type Labels = Partial<Record<Platform, string>>;

let shell: Awaited<ReturnType<typeof start_shell>>;

beforeAll(async () => {
    vi.mocked(get_platform).mockReturnValue("linux");
    shell = await start_shell();
});

beforeEach(() => {
    vi.resetAllMocks();
    vi.mocked(commands.list_languages).mockResolvedValue([]);
    vi.mocked(commands.list_spelling_languages).mockResolvedValue({available: [], default: []});
});

function on_every_system(label: string): Labels {
    return {macos: label, windows: label, linux: label};
}

// The label on each system that has the setting.
const checkboxes: [SectionId, keyof Settings, Labels][] = [
    ["general", "start_at_login", on_every_system("Start Zulip when you log in to your computer")],
    ["general", "start_minimized", on_every_system("Start with the window hidden")],
    ["general", "show_sidebar", on_every_system("Show the organization list")],
    [
        "general",
        "show_tray_icon",
        {
            macos: "Show Zulip in the menu bar",
            windows: "Show Zulip in the system tray",
            linux: "Show Zulip in the system tray",
        },
    ],
    [
        "general",
        "hide_menu_bar",
        {
            windows: "Hide the menu bar until you press Alt",
            linux: "Hide the menu bar until you press Alt",
        },
    ],
    ["general", "quit_on_close", on_every_system("Quit when you close the window")],
    ["general", "check_spelling", on_every_system("Check spelling while you type")],
    ["notifications", "do_not_disturb", on_every_system("Do not disturb")],
    ["notifications", "show_notifications", on_every_system("Show desktop notifications")],
    ["notifications", "mute_sounds", on_every_system("Mute notification sounds")],
    [
        "notifications",
        "show_unread_badge",
        {
            macos: "Show the unread count on the Dock icon",
            windows: "Show the unread count on the taskbar icon",
            linux: "Show the unread count on the app icon",
        },
    ],
    ["notifications", "flash_taskbar", {windows: "Flash the taskbar for new messages"}],
    ["files", "ask_where_to_save", on_every_system("Ask where to save each file")],
    ["updates", "update_automatically", on_every_system("Install updates automatically")],
    ["updates", "install_beta_updates", on_every_system("Get beta versions")],
];

describe.each(["macos", "windows", "linux"] as const)("on %s", (system) => {
    test.each(checkboxes)("in %s, a checkbox changes %s", (section_id, name, labels) => {
        vi.mocked(get_platform).mockReturnValue(system);
        const snapshot = example_snapshot();
        const value = snapshot.settings.settings[name];
        show_section(section_id);
        shell.show({...snapshot, view: "settings"});

        expect(text(`#setting-${name}-label`)).toBe(labels[system]);

        const checkbox = document.querySelector<HTMLInputElement>(`#setting-${name}`);
        if (checkbox !== null) {
            expect(checkbox.checked).toBe(value);
            checkbox.click();
            if (name === "update_automatically") {
                expect(commands.change_settings).toHaveBeenLastCalledWith(
                    expect.objectContaining({[name]: !value}),
                );
            } else {
                expect(commands.change_setting).toHaveBeenLastCalledWith(name, !value);
            }
        }
    });
});

test("the taskbar doesn't flash while the user doesn't want to be disturbed", () => {
    vi.mocked(get_platform).mockReturnValue("windows");
    const snapshot = example_snapshot();
    snapshot.settings.settings.do_not_disturb = true;
    show_section("notifications");
    shell.show({...snapshot, view: "settings"});

    const checkbox = document.querySelector<HTMLInputElement>("#setting-flash_taskbar")!;
    expect(checkbox.checked).toBe(false);
    expect(checkbox.disabled).toBe(true);
});

// The controls that are not settings.
const always_on: Partial<Record<SectionId, string[]>> = {
    organizations: ["Add organization"],
    updates: ["Check for updates"],
    advanced: ["Save logs", "Reset app"],
};

describe.each(["macos", "windows", "linux"] as const)("on %s", (system) => {
    test.each([
        "general",
        "notifications",
        "organizations",
        "files",
        "network",
        "shortcuts",
        "updates",
        "advanced",
    ] as const)("in %s, the user can't change what an administrator set", async (section_id) => {
        vi.mocked(get_platform).mockReturnValue(system);
        vi.mocked(commands.list_spelling_languages).mockResolvedValue({
            available: ["de", "fr"],
            default: ["de"],
        });
        // The app asks for the languages each time that the settings open.
        shell.show(example_snapshot());
        const snapshot = example_snapshot();
        const {settings} = snapshot.settings;
        settings.proxy_mode = "manual";
        settings.custom_css_file = "/zulip.css";
        snapshot.settings.locked = SETTING_NAMES;
        show_section(section_id);
        shell.show({...snapshot, view: "settings"});
        if (section_id === "general") {
            await vi.waitFor(() => {
                expect(document.querySelector(".chip")).not.toBeNull();
            });
        }

        const controls = [
            ...document.querySelectorAll<HTMLInputElement | HTMLSelectElement | HTMLButtonElement>(
                "main :is(input, select, button)",
            ),
        ];
        const turned_on = controls.filter((control) => !control.disabled);
        expect(turned_on.map((control) => control.textContent.trim())).toEqual(
            always_on[section_id] ?? [],
        );
    });
});
