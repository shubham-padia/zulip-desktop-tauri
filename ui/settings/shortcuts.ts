// The settings section that lists the keyboard shortcuts of the app.

import {type TemplateResult, html} from "lit-html";

import {$t} from "../i18n.ts";
import {get_platform} from "../platform.ts";

import type {Group, Section} from "./setting_rows.ts";

type Shortcut = {name: string; macos: string[]; other: string[]};

export function build_shortcuts_section(): Section {
    return {
        section_id: "shortcuts",
        name: $t({defaultMessage: "Shortcuts"}),
        icon_name: "keyboard",
        groups: [
            build_shortcut_group(
                $t({defaultMessage: "Organizations"}),
                $t({defaultMessage: "Organization shortcuts"}),
                get_organization_shortcuts(),
            ),
            {
                ...build_shortcut_group(
                    $t({defaultMessage: "App"}),
                    $t({defaultMessage: "App shortcuts"}),
                    get_app_shortcuts(),
                ),
                note: $t({
                    defaultMessage:
                        "Zulip's other shortcuts are in each organization. Press ? there to see them.",
                }),
            },
        ],
    };
}

function get_organization_shortcuts(): Shortcut[] {
    return [
        {
            name: $t({defaultMessage: "Switch to organization 1 to 9"}),
            macos: ["⌘", "1–9"],
            other: ["Ctrl", "1–9"],
        },
        {
            name: $t({defaultMessage: "Next organization"}),
            macos: ["⌃", "Tab"],
            other: ["Ctrl", "Tab"],
        },
        {
            name: $t({defaultMessage: "Previous organization"}),
            macos: ["⌃", "⇧", "Tab"],
            other: ["Ctrl", "Shift", "Tab"],
        },
        {
            name: $t({defaultMessage: "Add organization"}),
            macos: ["⇧", "⌘", "N"],
            other: ["Ctrl", "Shift", "N"],
        },
        {
            name: $t({defaultMessage: "Copy Zulip URL"}),
            macos: ["⇧", "⌘", "C"],
            other: ["Ctrl", "Shift", "C"],
        },
        {
            name: $t({defaultMessage: "Move an organization up or down"}),
            macos: ["⌥", "↑ ↓"],
            other: ["Alt", "↑ ↓"],
        },
        {
            name: $t({defaultMessage: "Move between the organizations and the page"}),
            macos: ["F6"],
            other: ["F6"],
        },
    ];
}

function get_app_shortcuts(): Shortcut[] {
    return [
        {name: $t({defaultMessage: "App settings"}), macos: ["⌘", ","], other: ["Ctrl", ","]},
        {
            name: $t({defaultMessage: "Do not disturb"}),
            macos: ["⇧", "⌘", "M"],
            other: ["Ctrl", "Shift", "M"],
        },
        {
            name: $t({defaultMessage: "Show or hide the organization list"}),
            macos: ["⇧", "⌘", "S"],
            other: ["Ctrl", "Shift", "S"],
        },
        {name: $t({defaultMessage: "Go back"}), macos: ["⌘", "←"], other: ["Alt", "←"]},
        {name: $t({defaultMessage: "Go forward"}), macos: ["⌘", "→"], other: ["Alt", "→"]},
        {name: $t({defaultMessage: "Reload"}), macos: ["⌘", "R"], other: ["Ctrl", "R"]},
        {
            name: $t({defaultMessage: "Hard reload"}),
            macos: ["⇧", "⌘", "R"],
            other: ["Ctrl", "Shift", "R"],
        },
        {name: $t({defaultMessage: "Zoom in"}), macos: ["⌘", "+"], other: ["Ctrl", "+"]},
        {name: $t({defaultMessage: "Zoom out"}), macos: ["⌘", "−"], other: ["Ctrl", "−"]},
        {name: $t({defaultMessage: "Reset zoom"}), macos: ["⌘", "0"], other: ["Ctrl", "0"]},
        {name: $t({defaultMessage: "Full screen"}), macos: ["⌃", "⌘", "F"], other: ["F11"]},
        {name: $t({defaultMessage: "Quit Zulip"}), macos: ["⌘", "Q"], other: ["Ctrl", "Q"]},
    ];
}

function build_shortcut_group(title: string, label: string, shortcuts: Shortcut[]): Group {
    return {
        title,
        rows: [
            {
                label,
                search_text: shortcuts.map(({name}) => name).join(" "),
                content: render_shortcut_table(label, shortcuts),
            },
        ],
    };
}

function render_shortcut_table(label: string, shortcuts: Shortcut[]): TemplateResult {
    return html`<table class="shortcut-keys" aria-label=${label}>
        <tbody>
            ${shortcuts.map(({name, macos, other}) => {
                const keys = get_platform() === "macos" ? macos : other;
                return html`<tr>
                    <th scope="row">${name}</th>
                    <td>${keys.map((key) => html`<kbd>${key}</kbd>`)}</td>
                </tr>`;
            })}
        </tbody>
    </table>`;
}
