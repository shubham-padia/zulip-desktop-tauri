// Where the user is in the settings. It stays the same until the app quits.

export type SectionId = "general" | "notifications" | "organizations" | "files";

export const settings_state: {section_id: SectionId; query: string} = {
    section_id: "general",
    query: "",
};

export function show_section(section_id: SectionId): void {
    settings_state.section_id = section_id;
    settings_state.query = "";
}
