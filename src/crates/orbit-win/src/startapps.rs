//! The apps Windows lists in Start (desktop programs and Store apps), read from the Applications folder (shell:AppsFolder). Each
//! starts with `shell:AppsFolder\<id>`.
use windows::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, IBindCtx, COINIT_MULTITHREADED};
use windows::Win32::UI::Shell::{
    BHID_EnumItems, FOLDERID_AppsFolder, IEnumShellItems, IShellItem, SHGetKnownFolderItem,
    KF_FLAG_DEFAULT, SIGDN, SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING,
};

#[derive(Debug, Clone, PartialEq)]
pub struct StartApp {
    pub name: String,
    /// What follows `shell:AppsFolder\` to start it.
    pub id: String,
}

fn name_of(item: &IShellItem, kind: SIGDN) -> String {
    // SAFETY: the shell returns a string it allocated; it is copied, then freed with the matching allocator.
    unsafe {
        match item.GetDisplayName(kind) {
            Ok(p) => {
                let s = p.to_string().unwrap_or_default();
                CoTaskMemFree(Some(p.0 as _));
                s
            }
            Err(_) => String::new(),
        }
    }
}

/// Every app in Start, by name. Uninstallers and help files listed there are left out.
pub fn list() -> Vec<StartApp> {
    let mut out: Vec<StartApp> = Vec::new();
    // SAFETY: COM calls on interfaces this function owns; they are released when dropped.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let Ok(folder) =
            SHGetKnownFolderItem::<IShellItem>(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)
        else {
            return out;
        };
        let Ok(items) =
            folder.BindToHandler::<_, IEnumShellItems>(None::<&IBindCtx>, &BHID_EnumItems)
        else {
            return out;
        };
        loop {
            let mut one = [None];
            let mut got = 0u32;
            if items.Next(&mut one, Some(&mut got)).is_err() || got == 0 {
                break;
            }
            let Some(item) = one[0].take() else { break };
            let name = name_of(&item, SIGDN_NORMALDISPLAY);
            let id = name_of(&item, SIGDN_PARENTRELATIVEPARSING);
            if keep(&name, &id) {
                out.push(StartApp { name, id });
            }
        }
    }
    tidy(out)
}

fn keep(name: &str, id: &str) -> bool {
    let n = name.to_lowercase();
    !name.trim().is_empty()
        && !id.trim().is_empty()
        && !n.contains("uninstall")
        && !n.starts_with("readme")
        && !id.to_lowercase().ends_with(".url")
        && !id.to_lowercase().ends_with(".chm")
}

/// Sorted by name, one entry per id.
fn tidy(mut apps: Vec<StartApp>) -> Vec<StartApp> {
    apps.sort_by_key(|a| a.name.to_lowercase());
    apps.dedup_by(|a, b| a.id == b.id);
    apps
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uninstallers_and_web_links_are_left_out() {
        assert!(keep(
            "Notepad",
            "Microsoft.WindowsNotepad_8wekyb3d8bbwe!App"
        ));
        assert!(!keep("Uninstall Foo", "C:\\foo\\unins000.exe"));
        assert!(!keep("Foo website", "https://foo/x.url"));
        assert!(!keep("", "x"));
    }

    #[test]
    fn apps_are_sorted_by_name_once_each() {
        let a = |n: &str, i: &str| StartApp {
            name: n.into(),
            id: i.into(),
        };
        let out = tidy(vec![
            a("zed", "1"),
            a("Alpha", "2"),
            a("beta", "3"),
            a("beta", "3"),
        ]);
        assert_eq!(
            out.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(),
            ["Alpha", "beta", "zed"]
        );
    }
}
