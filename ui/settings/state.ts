// Where the user is in the settings. It stays the same until the app quits.

import type {View} from "../../generated/View.ts";

export type SectionId =
    | "general"
    | "notifications"
    | "organizations"
    | "files"
    | "network"
    | "shortcuts"
    | "updates"
    | "advanced";

export const settings_state: {
    section_id: SectionId;
    query: string;
    // Where the user goes after the settings.
    view_before: View;
    // How often the settings were opened.
    visit: number;
    // How often any of the sections was opened.
    section_visit: number;
} = {
    section_id: "general",
    query: "",
    view_before: "organization",
    visit: 0,
    section_visit: 0,
};

export function show_section(section_id: SectionId): void {
    settings_state.section_id = section_id;
    settings_state.query = "";
    settings_state.section_visit += 1;
}
