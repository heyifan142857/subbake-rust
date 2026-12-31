pub fn pick(zh: bool, en: &'static str, zh_cn: &'static str) -> &'static str {
    if zh { zh_cn } else { en }
}

pub fn settings_field_label(zh: bool, label: &'static str) -> &'static str {
    if !zh {
        return label;
    }
    match label {
        "Name" => "名称",
        "Translator" | "Translation model" => "翻译模型",
        "Reviewer" | "Review model" => "审校模型",
        "Set as default" => "设为默认",
        "Thinking" => "思考模式",
        "Agent model" => "Agent 模型",
        "Source language" => "源语言",
        "Target language" => "目标语言",
        "Translation mode" => "翻译模式",
        "Concurrency" => "并发数",
        "Use cache" => "使用缓存",
        "Resume" => "断点续跑",
        other => other,
    }
}
