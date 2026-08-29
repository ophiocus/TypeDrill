//! The fixed text bank: assessment prose, and drills built to attack specific
//! key placements.
//!
//! Two groups, because they are two different exercises:
//!
//!   * [`Group::Prose`] — ordinary sentences in the register a real typing
//!     assessment uses. This is what a score is meant to be measured on, and
//!     it is the only group the reinforcement generator draws vocabulary
//!     from, because the point of practice is to type English faster.
//!   * [`Group::Placement`] — constructed drills, each aimed at one geography
//!     problem: a row the fingers have to leave home for, a lateral stretch,
//!     a same-finger collision, a shift reach, the number row. These are not
//!     prose and are not trying to be. A tutor's word run is the honest shape
//!     for training a placement, the same way the reinforcement drills are
//!     ladders rather than paragraphs.

/// Which kind of text an entry is, and therefore what it is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    Prose,
    Placement,
}

/// One fixed exercise. `id` is stable across releases — it is the key the
/// stored history hangs off, so renaming one throws away its recorded times.
pub struct Entry {
    pub id: &'static str,
    pub title: &'static str,
    /// One line naming what the exercise is trying to break.
    pub focus: &'static str,
    pub group: Group,
    pub text: &'static str,
}

pub fn entries() -> &'static [Entry] {
    ENTRIES
}

/// Every distinct word of the prose bank, lowercased, punctuation stripped.
/// Placement drills are deliberately excluded: their vocabulary is chosen for
/// geography rather than frequency, and seeding reinforcement drills from
/// "alfalfa" and "crabgrass" would train the wrong thing.
pub fn prose_words() -> Vec<String> {
    let mut set: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for e in ENTRIES.iter().filter(|e| e.group == Group::Prose) {
        for raw in e.text.split_whitespace() {
            let w: String = raw
                .chars()
                .filter(|c| c.is_alphabetic())
                .collect::<String>()
                .to_lowercase();
            if w.chars().count() >= 3 {
                set.insert(w);
            }
        }
    }
    set.into_iter().collect()
}

pub const ENTRIES: &[Entry] = &[
    // ----------------------------------------------------------------- prose
    Entry {
        id: "prose-oak",
        title: "The old oak",
        focus: "Plain narrative prose. The baseline run.",
        group: Group::Prose,
        text: "The old oak tree had stood at the edge of the meadow for longer than anyone could \
remember. Its massive branches stretched skyward, a shelter for birds and squirrels, a gathering \
place for those seeking shade. Generations had carved their initials into its bark, their love \
stories and friendships etched into its weathered skin. In the summer, children built tire swings \
from its sturdy limbs, their laughter ringing through the warm air. In autumn, golden leaves \
rained down like confetti, blanketing the ground in a crisp, colorful carpet.",
    },
    Entry {
        id: "prose-letter",
        title: "The letter",
        focus: "Long sentences, heavy comma load. Punctuation under pace.",
        group: Group::Prose,
        text:
            "The letter arrived on a Tuesday, which struck her as unremarkable until she read it \
twice. The handwriting belonged to someone who had not written to her in eleven years, and the \
return address was a town she had driven through once without stopping. She set it on the kitchen \
table and made coffee she did not want, because the ordinary motions of the morning felt like the \
only thing holding the hour together. Outside, a neighbor was scraping frost from a windshield.",
    },
    Entry {
        id: "prose-harbor",
        title: "Harbor time",
        focus: "Short clauses, frequent full stops.",
        group: Group::Prose,
        text: "Every harbor keeps its own time. The fishing boats leave before the light, their \
engines carrying across the water long after the hulls have disappeared, and the town wakes to the \
sound without quite noticing it. By seven the market is open, crates of ice and silver fish \
stacked under a canvas awning, and the same four men argue about the same weather they argued \
about yesterday. Nothing here is urgent, and yet nothing is ever late.",
    },
    Entry {
        id: "prose-library",
        title: "The reading room",
        focus: "Even, unhurried prose. Good for a clean accuracy run.",
        group: Group::Prose,
        text: "The library closed at eight, but the reading room emptied long before that. She \
liked the last hour best, when the radiators ticked and the only other sound was a page turning \
somewhere behind the stacks. There was a particular satisfaction in shelving a book correctly, in \
knowing that someone months from now would find exactly what they were looking for because she had \
put it where it belonged. Small order, quietly maintained, against a large and disorderly world.",
    },
    Entry {
        id: "prose-workshop",
        title: "The workshop",
        focus: "Concrete nouns, mixed sentence length.",
        group: Group::Prose,
        text: "He had built the workshop himself over two summers, and it showed in the places \
where his patience had run out. The door hung slightly wrong. The window on the north wall let in \
a draft he had promised for three winters to fix. But the bench was level, the tools hung in their \
outlines on the pegboard, and the light in the afternoon came in at exactly the angle he had hoped \
for when he first paced out the foundation in the wet grass.",
    },
    Entry {
        id: "prose-survey",
        title: "The night survey",
        focus: "Prose loaded with ght, thr and str. Hard reaches inside real sentences.",
        group: Group::Prose,
        text: "They thought the survey would take a fortnight and it took eight. Straight through \
the thickets, through the tight brush at the height of the drought, the strength of the light \
changing hour by hour until nothing looked the way the maps had taught them to expect. Every night \
they wrote it down: the length of the ridge, the depth of the stream, the strange brightness \
sitting over the northern slope. Nothing was straightforward. Everything was thoroughly, \
stubbornly worth the trouble it brought.",
    },
    Entry {
        id: "prose-clause",
        title: "The clause",
        focus: "Formal register with numbers, dates and capitals in the flow of the sentence.",
        group: Group::Prose,
        text: "The clause was added on 14 March 2024 and nobody read it until the following \
winter. It ran to 118 words, set out in a paragraph numbered 7.3, and it said that either party \
could withdraw with 30 days of written notice. Marcus signed it in a Tuesday meeting held between \
two other meetings, somewhere around 4 p.m., without asking what Section 9 referred to. By the \
time the question mattered, the answer had cost the office roughly 12 weeks and one very quiet \
Friday afternoon.",
    },
    Entry {
        id: "prose-quarry",
        title: "The quarry road",
        focus: "Rare letters and awkward runs kept inside ordinary prose.",
        group: Group::Prose,
        text: "The quarry road was exactly the kind of shortcut that costs you twenty minutes. \
Gravel, then a jagged switchback, then the bridge nobody had bothered to fix. Quiet, though, and \
the view from the top was worth the anxious crawl in second gear. Jack kept a box of equipment in \
the back, hexagonal wrenches and a jack that had seized up years ago, on the theory that the \
quarry would eventually require it. The quarry never did. The zigzag climb out did, twice.",
    },
    // ------------------------------------------------------------- placement
    Entry {
        id: "place-home",
        title: "Home row anchors",
        focus: "a s d f and j k l ; — the eight keys every other reach has to return to.",
        group: Group::Placement,
        text: "asdf jkl; asdf jkl; fdsa ;lkj fdsa ;lkj asdf jkl; fdsa ;lkj \
flask glass shall halls salad flash gala flags dash lash hash gash sash \
jail silk fails glad half hall lads lass fall gall dial jags flak skid \
alaska dallas alfalfa haggis gaslight shellfish falsehood \
a sad lad; a glad lass; all fall; half a flask; ask a lad; a lad shall ask \
flask glass shall halls salad flash gala flags dash lash hash gash sash \
all the halls fall half full; a glass, a flask, a salad, a flag",
    },
    Entry {
        id: "place-top-row",
        title: "Top row reaches",
        focus: "q w e r t y u i o p — every finger pulled up and away from home.",
        group: Group::Placement,
        text: "typewriter perpetuity proprietor repertoire prototype territory priority propriety \
reporter purport torpor trouper output puppetry require requite torture pretty power tower \
we were two you your quit quite queue trout route write wrote quote quiet \
type your quote power write quiet upper tower proper worry pretty output \
Type it out, then rewrite it. Your report requires two proper quotes. \
we type, you type, they type; put it out; try it, retire it, rewrite it \
power tower proper report require retire rewrite output outright priority",
    },
    Entry {
        id: "place-bottom-row",
        title: "Bottom row reaches",
        focus: "z x c v b n m — the row the fingers curl down to and then rush.",
        group: Group::Placement,
        text: "zebra buzz cabin convex maximum vacuum bronze combine number banner common nomad \
mumble bumble crumb climb nimble zinc vexing boxcar cavern canvas examine excavate nonzero \
buzzed bronzed vexed boxed mixed maximum minimum common cabin canvas cavern \
The zebra by the cabin vanished when the number came back nonzero. \
excavate examine exceed excel convex conviction combination number crumbs \
zinc bronze canvas cavern nomad nimble mumble bumble climb crumb comb bomb \
maximum vacuum minimum common banner cabin convex bronze buzz zebra",
    },
    Entry {
        id: "place-same-finger",
        title: "Same-finger collisions",
        focus: "ed de, un nu, ol lo, ik ki, ce ec — one finger, two keys, back to back.",
        group: Group::Placement,
        text: "deed decade decided deduce ceded receded deceive exceeded needed \
minimum minimal unjust unnumbered junction jumble munch number nunnery \
lonely solo polo follow hollow koala kilo milk likely kick kicked \
many myth hymn hymns nylon bunny funny honey money unlikely \
swear swim swap sworn wax waxed exact excess extra \
gravy brave great target greater bright bring brought \
A decade of deeds. The minimum number. A lonely solo, a hollow follow. \
deed decade minimum lonely solo kick likely swim swap many myth unjust \
decided deduce junction unnumbered exceeded hollow koala nylon honey",
    },
    Entry {
        id: "place-pinky",
        title: "Pinky load",
        focus: "q a z p and the punctuation column — weakest fingers, longest reaches.",
        group: Group::Placement,
        text: "quiz quartz plaza apply appall appeal apparel quarrel squall zeal azalea \
zap quip pizza puzzle paralyze paralysis appraisal apparatus aqua aquatic \
quizzical quarterly quadrant plaque opaque piazza pizzazz palazzo \
Quiz the quartz; apply the puzzle. Appalling, isn't it? Quiet, please. \
quiz; quartz; plaza; apply; appeal; quarrel; puzzle; azalea; aqua; zap \
what's a plaza? whose apparatus? Zoe's puzzle, Paz's quilt, Quinn's azalea \
apply appeal appall apparel apparatus appraisal quarrel squall quartz quiz",
    },
    Entry {
        id: "place-index-stretch",
        title: "Index stretches",
        focus: "t y g h b n — the six keys the index fingers reach sideways for.",
        group: Group::Placement,
        text: "brought thought bought fought height tighten brighten nightly mighty naughty \
hygiene highway bungalow hunting bunting gunmetal youth myth rhythm hybrid hydrogen \
thorny throng bygone tonight brightly tightly nothing anything everything \
The mighty youth brought a bright hybrid through the thorny highway. \
neighbor nightly brighten tighten thoughtful thoroughly throughout \
gh th ng ny by ty hy gy bt nt gn hn tn yn bn hb ub \
brought thought height hygiene highway youth rhythm hybrid mighty tonight",
    },
    Entry {
        id: "place-shift",
        title: "Shift discipline",
        focus: "Capitals with the opposite pinky. The reach most people fake with caps lock.",
        group: Group::Placement,
        text: "Monday Tuesday Wednesday Thursday Friday Saturday Sunday January February March \
April May June July August September October November December \
NASA IBM HTTP PDF USB GDPR ISO PhD CEO API JSON HTML CSV XML SQL \
Dr. Alvarez, Ms. Okonkwo, Mr. Zhang and Prof. Whitfield met in Zurich. \
The Pacific Northwest. New Brunswick. Quebec City. Buenos Aires. Cape Town. \
Xavier Quinn wrote to Priya Nagarajan about the Vancouver Zoning Board. \
Every Sentence Here Starts Capitalised, Which Is The Whole Point Of It.",
    },
    Entry {
        id: "place-punctuation",
        title: "Punctuation run",
        focus: "Comma, period, semicolon, colon, quotes, dash, question mark, apostrophe.",
        group: Group::Placement,
        text: "It was late - nearly eleven - and the note said only: \"Don't wait.\" \
She asked, \"Whose keys are these?\" He said, \"They're Alex's; I'd know them anywhere.\" \
Three things matter: accuracy, rhythm, and patience. Not speed; speed follows. \
Wait - what? Really? Yes, really. (That's the whole answer.) \
The list ran: eggs, flour, salt; then butter, sugar, and vanilla. \
\"Isn't it obvious?\" she said. \"It wasn't obvious to me,\" he replied. \
one, two; three: four - five. six? seven! eight's ninth \"tenth\"",
    },
    Entry {
        id: "place-numbers",
        title: "Number row",
        focus: "0 through 9 without looking down. The reach almost nobody practises.",
        group: Group::Placement,
        text: "Invoice 4417 for 32 units at 18.75 each, due on 2026-03-09, net 30. \
Call 555 0142 and quote reference 8830 before 17:45 on the 6th. \
The route runs 91 miles: 14 to the junction, 27 to the bridge, 50 beyond it. \
Order 10029 shipped 3 of 12 items; 9 remain, backordered until week 41. \
1234567890 0987654321 1029384756 5647382910 1111 2222 3333 4444 5555 \
Room 703, floor 7, building 2, gate 15, seat 38B, at 08:20 sharp. \
Add 25 and 76 to get 101; subtract 48 to get 53; divide by 4 to get 13.25.",
    },
    Entry {
        id: "place-symbols",
        title: "Shifted symbols",
        focus: "The number row with a pinky held down: bang, at, hash, dollar, percent, amp.",
        group: Group::Placement,
        text: "Save 25% on orders over $180 (code: SPRING&SAVE) - the offer ends soon! \
Contact billing@example.com or finance@example.com; ref #4417 & #4418. \
Totals: $1,204.50 + $86.25 = $1,290.75 (a 7% increase over last month). \
Fields are first_name, last_name, order_id & created_at - all required! \
100% of $50 is $50; 50% of $100 is also $50, which surprises people. \
#1 #2 #3 @home @work &co. *starred* (bracketed) [square] {curly} \
Why $? Why %? Why &? Because the pinky has to learn all three of them.",
    },
    Entry {
        id: "place-clusters",
        title: "Awkward clusters",
        focus: "ght tch scr spl thr nth mpt xtr ngth — the consonant runs that stall hands.",
        group: Group::Placement,
        text: "thought caught straight height weight freight slight bright fought brought \
watch kitchen scratch stretch sketch catch match batch pitch clutch \
splendid split splash sprawl scramble screen scripture strength length \
through throne thrown thread threat thrift twelfth sixths depths \
month months tenth ninth strengths lengths warmth breadth \
attempt prompt tempted exempt extract extreme extra exterior \
possibly probably nimbly humbly terribly assembly rhythm rhythmic technical",
    },
    Entry {
        id: "place-doubles",
        title: "Double letters",
        focus: "The keys you press twice and only register once when you are moving.",
        group: Group::Placement,
        text: "bookkeeper committee address success occurrence accommodate embarrass millennium \
possess assess bookkeeping balloon coffee sheriff necessary recommend beginning \
running sitting getting letting setting putting cutting hitting \
addressed committed occurred referred preferred transferred \
The committee will accommodate the bookkeeper's address; assess the occurrence. \
all well fill still small shall spell smell swell drill skill still \
bookkeeper committee accommodate embarrass millennium occurrence necessary",
    },
    Entry {
        id: "place-alternating",
        title: "Alternating hands",
        focus: "Words that hand off left to right on nearly every letter. Rhythm, not force.",
        group: Group::Placement,
        text: "authentic chairman dismal enchant endowment eighth elbow emblem entitle flame \
formal fuel giant idle island keyhole lament mango ornament pantry problem profit \
rigid ritual sight signal suspend theory tidy title torment usual visual vivid \
wisdom workmanship ambient auditor bicycle dormant duality element fight \
The auditor signed the formal title, then the chairman handled the emblem. \
island signal problem profit rigid ritual theory title visual wisdom \
eighth elbow emblem entitle flame formal giant idle keyhole lament mango",
    },
    Entry {
        id: "place-left-hand",
        title: "Left hand alone",
        focus: "qwert asdfg zxcvb only. Finds the fingers that have been coasting.",
        group: Group::Placement,
        text: "stewardesses aggregates exaggerated reserved deserved detected addressed \
abstracts aftereffects cabbages carefree cascades crabgrass dessert exceeded \
grade waste sweater retreat greatest sweetest saddest craters swagger \
we saw a great crate we rated a sweater we traded a dessert we wasted water \
sweat swear sweats swerve stagger stew stead steward stewards \
extra extract exceed exceeds exacts erased eraser erasers \
craft crafts drafts drags dregs edges eggs faces facts fades fears feast",
    },
    Entry {
        id: "place-right-hand",
        title: "Right hand alone",
        focus: "yuiop hjkl; nm only. The half of the board that hides its weaknesses.",
        group: Group::Placement,
        text: "monopoly opinion million lollipop minimum phylum hilly junk milk moon nylon \
onion pomp loop pull hymn hominy jumpy lumpy plump humpy nippy phony \
pin pun pull poll ploy pony pupil unpin uphill hilly holy homily \
you look up; I pull; my moon; him only; no minimum; only him \
jolly jumpy junky knoll limp limply lumpy monk pumpkin \
onion opinion million minimum monopoly lollipop unholy phylum \
kill kiln kilo mono moon moony noun null nun nylon",
    },
    Entry {
        id: "place-separators",
        title: "Mixed case and separators",
        focus: "camelCase, snake_case, hyphens and slashes — shift and pinky together.",
        group: Group::Placement,
        text: "firstName lastName orderId createdAt updatedAt totalAmount isActive hasAccess \
first_name last_name order_id created_at updated_at total_amount is_active \
read-only write-only end-to-end long-term follow-up up-to-date well-known \
2026-03-09 09/03/2026 N/A A/B either/or and/or km/h m/s 24/7 \
getUserById setDefaultValue parseIsoDate toUpperCase fromCharCode \
MAX_RETRIES DEFAULT_TIMEOUT API_BASE_URL LOG_LEVEL CACHE_TTL \
one-off two-part three-way four-fold five-star six-month twelve-hour",
    },
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn find(id: &str) -> &'static Entry {
        ENTRIES
            .iter()
            .find(|e| e.id == id)
            .unwrap_or_else(|| panic!("no catalogue entry {id}"))
    }

    #[test]
    fn every_entry_id_is_unique() {
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        for e in ENTRIES {
            assert!(seen.insert(e.id), "duplicate catalogue id: {}", e.id);
        }
    }

    #[test]
    fn every_entry_is_clean_single_line_typeable_text() {
        for e in ENTRIES {
            assert!(!e.text.contains('\n'), "{} contains a newline", e.id);
            assert!(!e.text.contains("  "), "{} contains a double space", e.id);
            assert!(!e.text.contains('\t'), "{} contains a tab", e.id);
            assert!(
                !e.text.starts_with(' ') && !e.text.ends_with(' '),
                "{} has edge whitespace",
                e.id
            );
            assert!(
                !e.title.is_empty() && !e.focus.is_empty(),
                "{} is undescribed",
                e.id
            );
            assert!(
                e.text.is_ascii(),
                "{} contains a non-ASCII character no keyboard drill should need",
                e.id
            );
        }
    }

    #[test]
    fn every_entry_is_long_enough_to_be_a_drill() {
        for e in ENTRIES {
            assert!(
                e.text.chars().count() >= 300,
                "{} is only {} chars",
                e.id,
                e.text.chars().count()
            );
        }
    }

    #[test]
    fn both_groups_are_populated() {
        assert!(ENTRIES.iter().filter(|e| e.group == Group::Prose).count() >= 5);
        assert!(
            ENTRIES
                .iter()
                .filter(|e| e.group == Group::Placement)
                .count()
                >= 12
        );
    }

    #[test]
    fn placement_drills_carry_the_characters_they_claim_to_train() {
        let t = |id: &str| find(id).text;
        assert!(
            t("place-numbers")
                .chars()
                .filter(|c| c.is_ascii_digit())
                .count()
                > 80,
            "the number drill barely has numbers in it"
        );
        for c in ['$', '%', '&', '#', '@', '+', '_'] {
            assert!(t("place-symbols").contains(c), "symbol drill lacks {c}");
        }
        for c in [';', ':', '"', '?', '-', '\'', '!'] {
            assert!(
                t("place-punctuation").contains(c),
                "punctuation drill lacks {c}"
            );
        }
        assert!(
            t("place-shift")
                .chars()
                .filter(|c| c.is_uppercase())
                .count()
                > 60,
            "the shift drill barely uses shift"
        );
    }

    #[test]
    fn the_one_hand_drills_stay_on_their_own_half_of_the_board() {
        const LEFT: &str = "qwertasdfgzxcvb";
        const RIGHT: &str = "yuiophjkl;nm";
        let words = |id: &str| -> Vec<String> {
            find(id)
                .text
                .split_whitespace()
                .map(|w| {
                    w.chars()
                        .filter(|c| c.is_alphabetic())
                        .collect::<String>()
                        .to_lowercase()
                })
                .filter(|w| !w.is_empty())
                .collect()
        };
        for w in words("place-left-hand") {
            assert!(
                w.chars().all(|c| LEFT.contains(c)),
                "left-hand drill leaks onto the right hand: {w}"
            );
        }
        for w in words("place-right-hand") {
            assert!(
                w.chars().all(|c| RIGHT.contains(c)),
                "right-hand drill leaks onto the left hand: {w}"
            );
        }
    }

    #[test]
    fn prose_words_are_drawn_only_from_prose() {
        let words = prose_words();
        assert!(words.contains(&"harbor".to_string()));
        assert!(words.iter().all(|w| w.chars().count() >= 3));
        // "alfalfa" exists only in a placement drill and must not leak into
        // the vocabulary the reinforcement generator builds from.
        assert!(!words.contains(&"alfalfa".to_string()));
        assert!(!words.contains(&"crabgrass".to_string()));
    }
}
