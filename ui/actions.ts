// What the user can do from more than one part of the app.

import type {Settings} from "../generated/Settings.ts";

import * as commands from "./commands.ts";
import {redraw} from "./redraw.ts";
import {type SectionId, show_section} from "./settings/settings_state.ts";

// The app logs why a command failed, and the shell shows it in the state.
export function run_in_background(command: Promise<unknown>): void {
    void log_failure(command);
}

async function log_failure(command: Promise<unknown>): Promise<void> {
    try {
        await command;
    } catch (error) {
        console.error(error);
        // A control that the user changed has to show the old value again.
        redraw();
    }
}

// What the user chose, until the app has saved it. The state can change for
// another reason in the meantime.
let unsaved: {[Name in keyof Settings]?: Settings[Name]} = {};

export function apply_unsaved_settings(settings: Settings): Settings {
    return {...settings, ...unsaved};
}

export function change_setting<Name extends keyof Settings>(
    name: Name,
    value: Settings[Name],
): void {
    run_in_background(save_settings({[name]: value}, commands.change_setting(name, value)));
}

// Changes all of these settings, or none of them.
export function change_settings(values: Partial<Settings>): void {
    run_in_background(save_settings(values, commands.change_settings(values)));
}

async function save_settings(values: Partial<Settings>, saving: Promise<void>): Promise<void> {
    unsaved = {...unsaved, ...values};
    redraw();
    try {
        await saving;
    } finally {
        // The user can choose again before this is saved.
        const saved = new Map<string, unknown>(Object.entries(values));
        unsaved = Object.fromEntries(
            Object.entries(unsaved).filter(
                ([name, value]) => !saved.has(name) || saved.get(name) !== value,
            ),
        );
        redraw();
    }
}

// Settings open where the user left them, unless something leads to a section.
export function open_settings(section?: SectionId): void {
    if (section !== undefined) {
        show_section(section);
    }
    run_in_background(commands.show_view("settings"));
}
