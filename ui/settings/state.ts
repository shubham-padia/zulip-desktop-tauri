// Where the user is in the settings. It stays the same until the app quits.

export type SectionId = "general" | "notifications" | "organizations" | "files" | "network";

export const settings_state: {
    section_id: SectionId;
    query: string;
    // How often any of the sections was opened.
    section_visit: number;
} = {
    section_id: "general",
    query: "",
    section_visit: 0,
};

export function show_section(section_id: SectionId): void {
    settings_state.section_id = section_id;
    settings_state.query = "";
    settings_state.section_visit += 1;
}
