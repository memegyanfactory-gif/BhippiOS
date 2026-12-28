//! Tool calls for models whose own chat template knows none: the engine then
//! leaves the tools out of what the model reads, and it cannot act at all.
//! The template here keeps the model's own marks for who speaks.

/// The marks of one family of models.
struct Marks {
    /// Only this family's templates have it.
    sign: &'static str,
    /// Before the rules; `None`: the family has no place for them, so they
    /// go before the user's first message.
    system: Option<&'static str>,
    user: &'static str,
    model: &'static str,
    end: &'static str,
    /// Around a tool call. A model writes the marks it saw while it learned:
    /// Gemma 3 makes code blocks of everything and never wrote the tags.
    call: (&'static str, &'static str),
}

const TAGS: (&str, &str) = ("<tool_call>\\n", "\\n</tool_call>");
const BLOCK: (&str, &str) = ("```tool_call\\n", "\\n```");

const CHATML: Marks = Marks {
    sign: "<|im_start|>",
    system: Some("<|im_start|>system\\n"),
    user: "<|im_start|>user\\n",
    model: "<|im_start|>assistant\\n",
    end: "<|im_end|>\\n",
    call: TAGS,
};

const FAMILIES: [Marks; 4] = [
    CHATML,
    Marks {
        sign: "<start_of_turn>",
        system: None,
        user: "<start_of_turn>user\\n",
        model: "<start_of_turn>model\\n",
        end: "<end_of_turn>\\n",
        call: BLOCK,
    },
    Marks {
        sign: "<|start_header_id|>",
        system: Some("<|start_header_id|>system<|end_header_id|>\\n\\n"),
        user: "<|start_header_id|>user<|end_header_id|>\\n\\n",
        model: "<|start_header_id|>assistant<|end_header_id|>\\n\\n",
        end: "<|eot_id|>",
        call: TAGS,
    },
    // Phi. Last: others use `<|end|>` too.
    Marks {
        sign: "<|end|>",
        system: Some("<|system|>\\n"),
        user: "<|user|>\\n",
        model: "<|assistant|>\\n",
        end: "<|end|>\\n",
        call: TAGS,
    },
];

const TEXT: &str = r#"{%- set ns = namespace(rules='', told=false) -%}
{%- if messages[0].role == 'system' -%}{%- set ns.rules = messages[0].content -%}{%- endif -%}
{%- if tools -%}
{%- set ns.rules = ns.rules + '\n\n# Tools\n\nYou can call these tools:\n<tools>' -%}
{%- for tool in tools -%}{%- set ns.rules = ns.rules + '\n' + (tool | tojson) -%}{%- endfor -%}
{%- set ns.rules = ns.rules + '\n</tools>\n\nTo call a tool, write its name and arguments as JSON between these marks, and nothing after them:\nCALL_MARK{"name": "tool-name", "arguments": {"argument": "value"}}CALLED_MARK\nThe result comes back between <tool_response> tags. Call a tool only when the request needs one; otherwise answer in plain words, without a tool call.' -%}
{%- endif -%}
{%- if ns.rules and SYSTEM -%}{{- 'SYSTEM_MARK' + ns.rules + 'END_MARK' -}}{%- set ns.told = true -%}{%- endif -%}
{%- for message in messages -%}
{%- if message.role == 'assistant' -%}
{{- 'MODEL_MARK' + (message.content or '') -}}
{%- if message.tool_calls -%}{%- for call in message.tool_calls -%}
{{- '\nCALL_MARK{"name": "' + call.function.name + '", "arguments": ' -}}
{{- call.function.arguments if call.function.arguments is string else (call.function.arguments | tojson) -}}
{{- '}CALLED_MARK' -}}
{%- endfor -%}{%- endif -%}
{{- 'END_MARK' -}}
{%- elif message.role == 'tool' -%}
{%- if loop.first or messages[loop.index0 - 1].role != 'tool' -%}{{- 'USER_MARK' -}}{%- endif -%}
{{- '<tool_response>\n' + (message.content or '') + '\n</tool_response>\n' -}}
{%- if loop.last or messages[loop.index0 + 1].role != 'tool' -%}{{- 'END_MARK' -}}{%- endif -%}
{%- elif not (loop.first and message.role == 'system') -%}
{{- 'USER_MARK' -}}
{%- if ns.rules and not ns.told -%}{{- ns.rules + '\n\n' -}}{%- set ns.told = true -%}{%- endif -%}
{{- (message.content or '') + 'END_MARK' -}}
{%- endif -%}
{%- endfor -%}
{%- if add_generation_prompt -%}{{- 'MODEL_MARK' -}}{%- endif -%}
"#;

/// A template with tools for a model whose own (`None`: it has none) lacks
/// them. `None` when its own is fine, or of a family not known here.
pub fn with_tools(own: Option<&str>) -> Option<String> {
    let marks = match own {
        Some(own) if own.contains("tools") => return None,
        Some(own) => FAMILIES.iter().find(|f| own.contains(f.sign))?,
        // What the engine takes then.
        None => &CHATML,
    };
    let text = TEXT
        .replace("and SYSTEM -", if marks.system.is_some() { "and true -" } else { "and false -" })
        .replace("SYSTEM_MARK", marks.system.unwrap_or_default())
        .replace("USER_MARK", marks.user)
        .replace("MODEL_MARK", marks.model)
        .replace("END_MARK", marks.end)
        .replace("CALL_MARK", marks.call.0)
        .replace("CALLED_MARK", marks.call.1);
    Some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_model_without_tools_gets_another_template() {
        assert!(with_tools(Some("<|im_start|>{% if tools %}")).is_none());
        assert!(with_tools(Some("something of its own")).is_none(), "its marks are not known");
        assert!(with_tools(None).unwrap().contains("<|im_start|>assistant"));
        let gemma = with_tools(Some("<start_of_turn>user {{ m }}<end_of_turn>")).unwrap();
        assert!(gemma.contains("<start_of_turn>model") && gemma.contains("rules and false"));
        assert!(gemma.contains("```tool_call\\n{") && !gemma.contains("<tool_call>"));
        for family in FAMILIES {
            let text = with_tools(Some(family.sign)).unwrap();
            assert!(!text.contains("_MARK") && !text.contains("and SYSTEM"));
        }
    }
}
