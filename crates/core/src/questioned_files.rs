use url::Url;

use crate::{ServerUrl, links::is_uploaded_file};

/// The files that can do harm, for Microsoft Edge. From
/// <https://learn.microsoft.com/deployedge/microsoft-edge-security-downloads-interruptions>,
/// and `jar`, which that list lacks.
const EXTENSIONS: &str = "\
    accda accdb accde accdr action ad ade adp apk app application appref-ms as asp asx bas bash \
    bat caction cdr cer chi chm cmd com command configprofile cpgz cpi cpl crt crx csh dart dc42 \
    deb definition der desktop dex diskcopy42 dmg dmgpart dvdr dylib efi eml exe fon fxp hlp htt \
    img imgpart inf ins internetconnect inu isp isu jar job js jse ksh lnk mad maf mag mam maq \
    mar mas mat mau mav maw mda mdb mde mdt mdw mdz mht mhtml mmc mobileconfig mpkg msc msg msh \
    msh1 msh1xml msh2 msh2xml mshxml msi msp mst ndif networkconnect ocx ops out oxt paf partial \
    pax pcd pet pif pkg pl plg prf prg ps1 ps1xml ps2 ps2xml psc1 psc2 pst pup py pyc pyo pyw rb \
    rdp reg rels rgs rpm run scr sct search-ms service settingcontent-ms sh shar shb shs slk slp \
    smi sparsebundle sparseimage svg tcsh toast u3p udif vb vbe vbs vbscript vdx vsd vsdm vsdx \
    vsmacros vss vssm vssx vst vstm vstx vsw vsx vtx wflow workflow ws wsc wsf wsh xip xml xnk \
    xrm-ms xsd xsl";

const UPLOADS: &str = "/user_uploads/";
/// Zulip sends a file from here as a download, also if a browser could show it.
const DOWNLOADS: &str = "/user_uploads/download/";

/// Returns where a web view can get an upload that `WebView2` asks a question
/// about, or nothing for other files.
///
/// A server can show some of these files as text at the first address. Not every
/// version of Zulip has the second one.
#[must_use]
pub fn questioned_upload(
    organization_url: &ServerUrl,
    url: &Url,
    file_name: &str,
) -> Option<Vec<Url>> {
    let (_, extension) = file_name.rsplit_once('.')?;
    let is_questioned = EXTENSIONS
        .split(' ')
        .any(|questioned| questioned.eq_ignore_ascii_case(extension));
    if !is_questioned || !is_uploaded_file(organization_url, url) {
        return None;
    }
    let mut addresses = vec![url.clone()];
    if !url.path().starts_with(DOWNLOADS)
        && let Some(path) = url.path().strip_prefix(UPLOADS)
    {
        let mut download = url.clone();
        download.set_path(&format!("{DOWNLOADS}{path}"));
        addresses.push(download);
    }
    Some(addresses)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn addresses(url: &str, file_name: &str) -> Option<Vec<String>> {
        let organization_url = ServerUrl::from_user_input("https://chat.example.com").unwrap();
        let url = Url::parse(url).unwrap();
        let addresses = questioned_upload(&organization_url, &url, file_name)?;
        Some(addresses.into_iter().map(Into::into).collect())
    }

    #[test]
    fn a_program_in_the_organization_has_two_addresses() {
        assert_eq!(
            addresses(
                "https://chat.example.com/user_uploads/2/a/Set%20up.EXE",
                "Set up.EXE"
            ),
            Some(vec![
                "https://chat.example.com/user_uploads/2/a/Set%20up.EXE".to_owned(),
                "https://chat.example.com/user_uploads/download/2/a/Set%20up.EXE".to_owned(),
            ])
        );
        let download = "https://chat.example.com/user_uploads/download/2/a/setup.msi";
        assert_eq!(
            addresses(download, "setup.msi"),
            Some(vec![download.to_owned()])
        );
    }

    #[test]
    fn nobody_asks_about_other_files() {
        for (url, file_name) in [
            ("https://chat.example.com/user_uploads/2/a/b.pdf", "b.pdf"),
            ("https://chat.example.com/user_uploads/2/a/exe", "exe"),
            ("https://chat.example.com/other/setup.exe", "setup.exe"),
            (
                "https://example.com/user_uploads/2/a/setup.exe",
                "setup.exe",
            ),
        ] {
            assert_eq!(addresses(url, file_name), None, "{url}");
        }
    }
}
