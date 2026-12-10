use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Ok,
    Info,
    Warn,
    Crit,
}

impl Level {
    pub fn label(self) -> &'static str {
        match self {
            Level::Ok => "норма",
            Level::Info => "инфо",
            Level::Warn => "внимание",
            Level::Crit => "критично",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Finding {
    pub level: Level,
    pub title: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Row {
    pub key: String,
    pub value: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub level: Option<Level>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Group {
    pub title: String,
    pub rows: Vec<Row>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Section {
    pub id: &'static str,
    pub title: &'static str,
    pub findings: Vec<Finding>,
    pub groups: Vec<Group>,

    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub errors: Vec<String>,
}

impl Section {
    pub fn new(id: &'static str, title: &'static str) -> Self {
        Self {
            id,
            title,
            findings: vec![],
            groups: vec![],
            errors: vec![],
        }
    }

    #[allow(dead_code)]
    pub fn unsupported(id: &'static str, title: &'static str) -> Self {
        let mut s = Self::new(id, title);
        s.find(
            Level::Info,
            "Модуль пока не реализован для этой ОС",
            format!(
                "Глубокая диагностика есть для macOS и Windows. Текущая ОС: {}.",
                std::env::consts::OS
            ),
        );
        s
    }

    #[allow(dead_code)]
    pub fn unread(&mut self, why: impl Into<String>) {
        self.find(
            Level::Info,
            "Данные не получены",
            format!("{}. Раздел не проверен.", why.into()),
        );
    }

    pub fn find(&mut self, level: Level, title: impl Into<String>, detail: impl Into<String>) {
        self.findings.push(Finding {
            level,
            title: title.into(),
            detail: detail.into(),
        });
    }

    pub fn group(&mut self, title: impl Into<String>) -> &mut Group {
        self.groups.push(Group {
            title: title.into(),
            rows: vec![],
        });
        self.groups.last_mut().unwrap()
    }

    pub fn error(&mut self, e: impl Into<String>) {
        self.errors.push(e.into());
    }

    pub fn worst(&self) -> Level {
        self.findings
            .iter()
            .map(|f| f.level)
            .max()
            .unwrap_or(Level::Ok)
    }
}

impl Group {
    pub fn row(&mut self, key: impl Into<String>, value: impl ToString) -> &mut Self {
        self.rows.push(Row {
            key: key.into(),
            value: value.to_string(),
            level: None,
        });
        self
    }

    pub fn row_lvl(
        &mut self,
        key: impl Into<String>,
        value: impl ToString,
        level: Level,
    ) -> &mut Self {
        self.rows.push(Row {
            key: key.into(),
            value: value.to_string(),
            level: Some(level),
        });
        self
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Report {
    pub iris_version: &'static str,
    pub generated_at: String,
    pub host: String,
    pub os: String,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub job: Option<Job>,
    pub sections: Vec<Section>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Job {
    pub order: String,
    pub client: String,
    pub complaint: String,
    pub technician: String,
}

impl Report {
    pub fn all_findings(&self) -> Vec<(&'static str, &Finding)> {
        let mut v: Vec<_> = self
            .sections
            .iter()
            .flat_map(|s| s.findings.iter().map(move |f| (s.title, f)))
            .collect();
        v.sort_by_key(|x| std::cmp::Reverse(x.1.level));
        v
    }
}
