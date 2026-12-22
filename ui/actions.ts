// What the user can do from more than one part of the app.

import type {Settings} from "../generated/Settings.ts";

import * as commands from "./commands.ts";
import {redraw} from "./redraw.ts";

// The app logs why a command failed, and the shell shows it in the state.
export function run(command: Promise<unknown>): void {
    void ignore_failure(command);
}

async function ignore_failure(command: Promise<unknown>): Promise<void> {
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

export function with_unsaved(settings: Settings): Settings {
    return {...settings, ...unsaved};
}

export function change_setting<Name extends keyof Settings>(
    name: Name,
    value: Settings[Name],
): void {
    run(save_setting(name, value));
}

async function save_setting<Name extends keyof Settings>(
    name: Name,
    value: Settings[Name],
): Promise<void> {
    unsaved = {...unsaved, [name]: value};
    redraw();
    try {
        await commands.change_setting(name, value);
    } finally {
        // The user can choose again before this one is saved.
        if (unsaved[name] === value) {
            const {[name]: _, ...others} = unsaved;
            unsaved = others;
            redraw();
        }
    }
}
