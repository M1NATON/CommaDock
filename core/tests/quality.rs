use prooflet_core::{EnglishPunctuator, Punctuator, punctuation_preserves_words};
use std::path::PathBuf;

// Twenty distinct contexts × five subjects per language, including intact sentences.
const RU: [&str; 20] = [
    "где сейчас {name}",
    "{name} ты дома",
    "когда {name} вернётся",
    "{name} сказал что всё готово",
    "кажется {name} уже здесь",
    "привет {name} как дела",
    "сегодня {name} проверит API",
    "{name} пишет код на Rust",
    "{name} заплатит 12.50 рублей",
    "{name} проверь `recievedMessage` сегодня",
    "вот адрес {name} team@example.org",
    "{name} открой https://example.org/Case",
    "{name} как настроение 🙂",
    "здравствуйте\r\nгде {name}",
    "{name} приехал.",
    "Где {name}?",
    "Привет, {name}!",
    "Я знаю, что {name} дома.",
    "{name} проверил API.",
    "Сегодня {name} работает дома.",
];
const EN: [&str; 20] = [
    "where is {name} now",
    "{name} are you home",
    "when will {name} return",
    "{name} said that everything was ready",
    "perhaps {name} is already here",
    "hello {name} how are you",
    "today {name} will check the API",
    "{name} writes code in Rust",
    "{name} paid 12.50 dollars",
    "{name} check `recievedMessage` today",
    "contact {name} at team@example.org",
    "{name} open https://example.org/Case",
    "{name} how are you 🙂",
    "good morning\r\nwhere is {name}",
    "{name} arrived.",
    "Where is {name}?",
    "Hello, {name}!",
    "I know that {name} is home.",
    "{name} checked the API.",
    "Today {name} works from home.",
];

fn corpus(
    templates: [&str; 20],
    names: [&str; 5],
    mut restore: impl FnMut(&str) -> anyhow::Result<String>,
) {
    let mut damaged = vec![];
    let mut changed = 0;
    for name in names {
        for (i, template) in templates.iter().enumerate() {
            let input = template.replace("{name}", name);
            let output = restore(&input).unwrap();
            assert!(
                punctuation_preserves_words(&input, &output),
                "{input} → {output}"
            );
            for literal in [
                name,
                "12.50",
                "`recievedMessage`",
                "team@example.org",
                "https://example.org/Case",
                "API",
                "Rust",
                "🙂",
                "\r\n",
            ] {
                if input.contains(literal) {
                    assert!(output.contains(literal), "{input} → {output}");
                }
            }
            if i >= 14 && input != output {
                damaged.push((input, output));
            } else if i < 14 && input != output {
                changed += 1;
            }
        }
    }
    println!("Changed {changed}/70; damaged {}/30", damaged.len());
    assert!(changed >= 35, "too few edits: {changed}");
    assert!(
        damaged.is_empty(),
        "already correct text changed: {damaged:?}"
    );
}

fn models() -> PathBuf {
    PathBuf::from(std::env::var_os("PROOFLET_MODELS").expect("set PROOFLET_MODELS"))
}
#[test]
#[ignore = "requires local models and ONNX Runtime"]
fn russian_quality() {
    let mut model = Punctuator::load(&models().join("rupunct")).unwrap();
    let long = format!("  {}\r\n\t`x`  Привет, мир!", "Привет, мир! ".repeat(120));
    assert_eq!(model.restore(&long).unwrap(), long);
    corpus(
        RU,
        ["Антон", "Олег", "Иван", "Михаил", "Павел"],
        |s| model.restore(s),
    );
}
#[test]
#[ignore = "requires local models and ONNX Runtime"]
fn english_quality() {
    let mut model = EnglishPunctuator::load(&models().join("enpunct")).unwrap();
    let long = format!("  {}\r\n\t`x`  Hello, world!", "Hello, world! ".repeat(120));
    assert_eq!(model.restore(&long).unwrap(), long);
    corpus(EN, ["John", "Anna", "Kate", "Michael", "Paul"], |s| {
        model.restore(s)
    });
}
