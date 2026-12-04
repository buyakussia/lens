//! Создание файлов: папка, куда Claude сохраняет документы, Python с библиотеками для
//! DOCX / PPTX / XLSX / PDF и поиск файлов, которые появились во время ответа.
//!
//! Безопасность: Claude может писать инструментом Write только в папку файлов и в рабочую
//! папку Lens, а из команд ему доступен лишь Python из окружения Lens. Сам Python запускается
//! в песочнице Claude Code (bubblewrap), где запись разрешена только в эти же папки.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    process::Command,
    time::SystemTime,
};

/// Что разрешено Claude для создания файлов.
#[derive(Clone, Debug, Default)]
pub struct FileAccess {
    /// Куда сохранять готовые файлы.
    pub dir: PathBuf,
    /// Python с библиотеками для документов (None — только текстовые файлы).
    pub python: Option<PathBuf>,
}

impl FileAccess {
    /// Доступ по настройкам: папка из настроек или ~/Documents/Lens, Python из окружения Lens.
    pub fn from_config(custom_dir: &str) -> Self {
        FileAccess { dir: output_dir(custom_dir), python: python() }
    }
}

/// Папка для созданных файлов: заданная в настройках или ~/Documents/Lens.
pub fn output_dir(custom: &str) -> PathBuf {
    let c = custom.trim();
    if !c.is_empty() {
        return match c.strip_prefix("~/") {
            Some(rest) => dirs::home_dir().unwrap_or_default().join(rest),
            None => PathBuf::from(c),
        };
    }
    dirs::document_dir().or_else(dirs::home_dir).unwrap_or_default().join("Lens")
}

/// Окружение Python, которое создаёт install.sh.
pub fn tools_dir() -> PathBuf {
    crate::paths::data_dir(crate::config::APP).join("tools")
}

pub fn python() -> Option<PathBuf> {
    let p = if cfg!(windows) { tools_dir().join("Scripts").join("python.exe") } else { tools_dir().join("bin").join("python") };
    p.is_file().then_some(p)
}

/// Шрифт с кириллицей для PDF (обычный, жирный): встроенные шрифты reportlab её не показывают.
fn cyrillic_fonts() -> Option<(String, String)> {
    let find = |pattern: &str| -> Option<String> {
        let out = Command::new("fc-match").args(["-f", "%{file}", pattern]).output().ok()?;
        let p = String::from_utf8(out.stdout).ok()?;
        (p.ends_with(".ttf") && Path::new(&p).is_file()).then_some(p)
    };
    let regular = find("sans:lang=ru")?;
    let bold = find("sans:bold:lang=ru").unwrap_or_else(|| regular.clone());
    Some((regular, bold))
}

/// Правила для --allowedTools: запись в папку файлов и в папку скриптов, запуск Python.
pub fn allowed_tools(fa: &FileAccess, work_dir: &Path) -> Vec<String> {
    // «//путь» — абсолютный путь в правилах Claude Code. Запись инструментами Write и Edit
    // разрешает правило Edit(…): правило Write(…) Claude Code не учитывает.
    let edit = |dir: &Path| format!("Edit(/{}/**)", dir.display());
    let mut v = vec![edit(&fa.dir), edit(&scripts_dir(work_dir)), "Glob".to_string()];
    if let Some(py) = &fa.python {
        v.push(format!("Bash({}:*)", py.display()));
    }
    v
}

/// Песочница для команд: запись только в рабочую папку и папки из --add-dir, без сети,
/// без выхода из песочницы.
pub const SANDBOX_SETTINGS: &str =
    r#"{"sandbox":{"enabled":true,"autoAllowBashIfSandboxed":false,"allowUnsandboxedCommands":false}}"#;

pub fn scripts_dir(work_dir: &Path) -> PathBuf {
    work_dir.join("scripts")
}

/// Указания для Claude: куда сохранять и чем делать файлы.
pub fn instructions(fa: &FileAccess, work_dir: &Path) -> String {
    let dir = fa.dir.display();
    let mut s = format!(
        "Создание файлов. Если пользователь просит документ, таблицу, презентацию, PDF, график или \
         другой файл — создай его, а не описывай словами.\n\
         - Готовые файлы сохраняй только в папку {dir}. Имя — короткое и понятное, на языке \
         пользователя. Существующий файл не перезаписывай без просьбы: добавь к имени номер.\n\
         - Текстовые форматы (.txt, .md, .csv, .html, .json, .svg, код) пиши инструментом Write.\n"
    );
    match &fa.python {
        Some(py) => {
            let scripts = scripts_dir(work_dir);
            s.push_str(&format!(
                "- Для .docx, .pptx, .xlsx, .pdf и графиков пиши скрипт на Python: сохрани его \
                 инструментом Write в {scripts}/ и запусти командой `{py} {scripts}/имя.py`. \
                 Установлены python-docx, python-pptx, openpyxl, reportlab, pypdf, matplotlib, Pillow. \
                 Другие команды недоступны, сети нет, pip install не работает.\n\
                 - Прочитать вложенный .docx, .pptx или .xlsx тоже можно этим Python.\n",
                scripts = scripts.display(),
                py = py.display()
            ));
            if let Some((regular, bold)) = cyrillic_fonts() {
                s.push_str(&format!(
                    "- В PDF через reportlab зарегистрируй шрифт с кириллицей (TTFont): {regular}, \
                     жирный — {bold}. Встроенные шрифты кириллицу не показывают.\n"
                ));
            }
            s.push_str(
                "- Оформляй аккуратно: заголовки, отступы, таблицы с границами; у презентации — \
                 единый стиль слайдов и не больше 6 пунктов на слайде. После создания проверь файл \
                 (открой его тем же Python) и исправь ошибки.\n",
            );
        }
        None => s.push_str(
            "- Python для .docx, .pptx, .xlsx и .pdf не установлен: предложи пользователю \
             запустить install.sh из папки Lens заново, а пока сделай файл в текстовом формате \
             (.md, .html, .csv).\n",
        ),
    }
    s.push_str(
        "- В ответе одной-двумя фразами скажи, что сделано. Путь к файлу не пиши: Lens сам покажет \
         файл с кнопкой «Открыть».",
    );
    s
}

/// Снимок папки: файл → время изменения.
pub type Snapshot = HashMap<PathBuf, SystemTime>;

pub fn snapshot(dir: &Path) -> Snapshot {
    let mut m = HashMap::new();
    walk(dir, 0, &mut m);
    m
}

fn walk(dir: &Path, depth: usize, m: &mut Snapshot) {
    if depth > 2 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let name = e.file_name();
        let name = name.to_string_lossy();
        // скрытые, временные файлы офиса (~$…, .~lock) и кэш Python
        if name.starts_with('.') || name.starts_with('~') || name.ends_with(".tmp") || name == "__pycache__" {
            continue;
        }
        let Ok(md) = e.metadata() else { continue };
        if md.is_dir() {
            walk(&e.path(), depth + 1, m);
        } else if md.is_file() {
            if let Ok(t) = md.modified() {
                m.insert(e.path(), t);
            }
        }
    }
}

/// Сколько файлов показывать под одним ответом.
const MAX_SHOWN: usize = 12;

/// Файлы, которые появились или изменились после снимка, в порядке создания.
pub fn changed(dir: &Path, before: &Snapshot) -> Vec<PathBuf> {
    let mut v: Vec<(PathBuf, SystemTime)> =
        snapshot(dir).into_iter().filter(|(p, t)| before.get(p) != Some(t)).collect();
    v.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
    v.into_iter().take(MAX_SHOWN).map(|(p, _)| p).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_new_and_modified_files_only() {
        let dir = std::env::temp_dir().join(format!("lens-files-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("old.txt"), "a").unwrap();
        std::fs::write(dir.join("same.txt"), "a").unwrap();
        let before = snapshot(&dir);
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(dir.join("old.txt"), "b").unwrap();
        std::fs::write(dir.join("sub/new.docx"), "x").unwrap();
        std::fs::write(dir.join(".~lock.new.docx#"), "x").unwrap();
        let got: Vec<String> = changed(&dir, &before)
            .iter()
            .map(|p| p.strip_prefix(&dir).unwrap().display().to_string())
            .collect();
        assert_eq!(got, vec!["old.txt", "sub/new.docx"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rules_use_absolute_paths() {
        let fa = FileAccess { dir: "/home/u/Documents/Lens".into(), python: Some("/p/bin/python".into()) };
        let r = allowed_tools(&fa, Path::new("/w"));
        assert!(r.contains(&"Edit(//home/u/Documents/Lens/**)".to_string()));
        assert!(r.contains(&"Edit(//w/scripts/**)".to_string()));
        assert!(r.contains(&"Bash(/p/bin/python:*)".to_string()));
        // запись куда угодно не разрешается
        assert!(!r.iter().any(|x| x == "Write" || x == "Edit" || x == "Bash"));
    }

    /// Настоящий Claude Code делает документ через тот же запуск, что и Lens:
    /// LENS_LIVE_PROMPT="…" cargo test -p lens-core live_creates_file -- --ignored --nocapture
    #[test]
    #[ignore = "запускает настоящий Claude Code"]
    fn live_creates_file() {
        use crate::claude::{ask, Event, Request};
        let base = dirs::cache_dir().unwrap().join(format!("lens-live-{}", std::process::id()));
        let (work, out) = (base.join("work"), base.join("out"));
        std::fs::create_dir_all(&out).unwrap();
        let fa = FileAccess { dir: out.clone(), python: python() };
        let prompt = std::env::var("LENS_LIVE_PROMPT")
            .unwrap_or_else(|_| "Сделай документ Word «Список покупок» с таблицей из 3 продуктов и ценами.".into());
        let req = Request {
            question: prompt,
            model: std::env::var("LENS_LIVE_MODEL").unwrap_or_else(|_| "sonnet".into()),
            timeout: std::time::Duration::from_secs(300),
            files: Some(fa),
            ..Default::default()
        };
        let before = snapshot(&out);
        let (tx, rx) = std::sync::mpsc::channel();
        ask(req, &work, move |ev| {
            if let Event::Tool(n) = &ev {
                eprintln!("[tool] {n}");
            }
            if let Event::Done(o) = ev {
                let _ = tx.send(o);
            }
        })
        .unwrap();
        let o = rx.recv().unwrap();
        eprintln!("answer: {:?}\nerror: {:?}", o.result, o.error_text());
        let made = changed(&out, &before);
        eprintln!("files: {made:?}");
        assert!(!made.is_empty(), "Claude не создал файл");
        assert!(std::fs::read_dir(&base).unwrap().count() > 0);
        eprintln!("kept for inspection: {}", base.display());
    }

    #[test]
    fn custom_dir_expands_home() {
        let home = dirs::home_dir().unwrap();
        assert_eq!(output_dir("~/Docs"), home.join("Docs"));
        assert_eq!(output_dir("/srv/x"), PathBuf::from("/srv/x"));
    }
}
