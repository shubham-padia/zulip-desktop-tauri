// Where the user is in the settings. It stays the same until the app quits.

export type SectionId = "general" | "organizations";

export const settings_state: {section_id: SectionId} = {
    section_id: "general",
};

export function show_section(section_id: SectionId): void {
    settings_state.section_id = section_id;
}
