//! The Guided flow's sections: docs, concepts, threads, adoption groups, removals,
//! compositions, resources, tests, noise; and the edges they rest on (containment,
//! inheritance, old-side references).

mod support;

use reviewer_structure::{
    Direction, LinkKind, StructureOptions, TestMatcher, TestPlacement, module_of,
};
use support::{Fixture, node, section_node_ids, sections};

#[test]
fn docs_lead_and_resources_and_noise_trail() {
    let s = Fixture::new()
        .modified("README.md", "# App\n", "# App\n\nNow with totals.\n")
        .modified(
            "app/total.py",
            "def total(xs):\n    return sum(xs)\n",
            "def total(xs):\n    return sum(xs) or 0\n",
        )
        .modified("data/rates.json", "{\"a\": 1}\n", "{\"a\": 2}\n")
        .noise("poetry.lock", "a\n", "b\n")
        .build();
    assert_eq!(
        sections(&s),
        [
            "intro: Intro",
            "thread: total",
            "resources: Resources",
            "noise: Generated and noise"
        ]
    );
}

/// `Money` changes and three changed functions in two files use it.
fn money_fixture() -> Fixture {
    Fixture::new()
        .modified(
            "app/money.py",
            "class Money:\n    currency = 'EUR'\n\n    def __init__(self, cents):\n        self.cents = cents\n",
            "class Money:\n    currency = 'PLN'\n\n    def __init__(self, cents):\n        self.cents = cents\n",
        )
        .modified(
            "app/invoice.py",
            "from app.money import Money\n\n\ndef invoice_total():\n    return Money(1)\n\n\ndef invoice_tax():\n    return Money(3)\n",
            "from app.money import Money\n\n\ndef invoice_total():\n    return Money(2)\n\n\ndef invoice_tax():\n    return Money(4)\n",
        )
        .modified(
            "app/report.py",
            "from app.money import Money\n\n\ndef report():\n    return Money(5)\n",
            "from app.money import Money\n\n\ndef report():\n    return Money(6)\n",
        )
}

#[test]
fn a_symbol_used_across_files_is_a_new_concept_read_first() {
    let s = money_fixture().build();
    assert_eq!(
        sections(&s),
        ["concepts: New concepts", "adoption: Adopting Money"]
    );
    assert_eq!(
        section_node_ids(&s, "concepts: New concepts"),
        ["app/money.py#class:Money"]
    );
    // Sites whose only changed dependency is the concept are reviewed as one batch.
    assert_eq!(
        section_node_ids(&s, "adoption: Adopting Money"),
        [
            "app/invoice.py#function:invoice_total",
            "app/invoice.py#function:invoice_tax",
            "app/report.py#function:report",
        ]
    );
}

#[test]
fn code_that_starts_using_the_same_unchanged_helper_is_one_adoption_group() {
    let site = |name: &str| {
        (
            format!("def {name}(x):\n    return str(x)\n"),
            format!("from lib.fmt import money\n\n\ndef {name}(x):\n    return money(x)\n"),
        )
    };
    let (a_old, a_new) = site("show_a");
    let (b_old, b_new) = site("show_b");
    let (c_old, c_new) = site("show_c");
    let s = Fixture::new()
        .unchanged(
            "lib/fmt.py",
            "def money(cents):\n    return f'{cents / 100:.2f}'\n",
        )
        .modified("app/a.py", &a_old, &a_new)
        .modified("app/b.py", &b_old, &b_new)
        .modified("app/c.py", &c_old, &c_new)
        .build();
    assert_eq!(sections(&s), ["adoption: Adopting money"]);
    assert_eq!(
        section_node_ids(&s, "adoption: Adopting money"),
        [
            "app/a.py#function:show_a",
            "app/b.py#function:show_b",
            "app/c.py#function:show_c",
        ]
    );
}

#[test]
fn a_step_composing_separate_threads_comes_after_the_last_of_them() {
    let chain = |name: &str| {
        (
            format!(
                "def {name}_core():\n    return 1\n\n\ndef {name}():\n    return {name}_core()\n"
            ),
            format!(
                "def {name}_core():\n    return 2\n\n\ndef {name}():\n    return {name}_core() + 1\n"
            ),
        )
    };
    let (a_old, a_new) = chain("alpha");
    let (b_old, b_new) = chain("beta");
    let (c_old, c_new) = chain("gamma");
    let s = Fixture::new()
        .modified("app/alpha.py", &a_old, &a_new)
        .modified("app/beta.py", &b_old, &b_new)
        .modified("app/gamma.py", &c_old, &c_new)
        .modified(
            "app/main.py",
            "from app.alpha import alpha\nfrom app.beta import beta\nfrom app.gamma import gamma\n\n\ndef wire():\n    return alpha(), beta(), gamma()\n",
            "from app.alpha import alpha\nfrom app.beta import beta\nfrom app.gamma import gamma\n\n\ndef wire():\n    return [alpha(), beta(), gamma()]\n",
        )
        .build();
    assert_eq!(
        sections(&s),
        [
            "thread: alpha",
            "thread: beta",
            "thread: gamma",
            "composition: wire"
        ]
    );
    assert_eq!(
        section_node_ids(&s, "thread: alpha"),
        [
            "app/alpha.py#function:alpha_core",
            "app/alpha.py#function:alpha"
        ]
    );
}

/// `old_total` is deleted; `summary` stops using it.
fn removal_fixture() -> Fixture {
    Fixture::new()
        .deleted("app/legacy.py", "def old_total(xs):\n    return sum(xs)\n")
        .modified(
            "app/report.py",
            "from app.legacy import old_total\n\n\ndef summary(xs):\n    return old_total(xs)\n",
            "def summary(xs):\n    return len(xs)\n",
        )
}

#[test]
fn deleted_code_is_a_removal_with_the_sites_that_dropped_it() {
    let s = removal_fixture().build();
    assert_eq!(sections(&s), ["removal: Removed old_total"]);
    assert_eq!(
        section_node_ids(&s, "removal: Removed old_total"),
        [
            "app/legacy.py#function:old_total",
            "app/report.py#function:summary"
        ]
    );
    let dropped = &node(&s, "app/report.py#function:summary").depends_on;
    assert_eq!(dropped.len(), 1);
    assert_eq!(dropped[0].node, "app/legacy.py#function:old_total");
    assert!(dropped[0].removed);

    // Without the base revision there are no old-side edges: the site stays a thread.
    let s = removal_fixture().build_without_base();
    assert_eq!(
        sections(&s),
        ["thread: summary", "removal: Removed old_total"]
    );
}

#[test]
fn members_link_to_their_class_and_overrides_to_the_base_member() {
    let s = Fixture::new()
        .modified(
            "app/shape.py",
            "class Shape:\n    sides = 3\n\n    def area(self):\n        return 1\n",
            "class Shape:\n    sides = 4\n\n    def area(self):\n        return 2\n",
        )
        .modified(
            "app/ports.py",
            "class Store:\n    def save(self, x):\n        raise NotImplementedError\n",
            "class Store:\n    def save(self, x):\n        raise NotImplementedError('save')\n",
        )
        .modified(
            "app/sql.py",
            "from app.ports import Store\n\n\nclass SqlStore(Store):\n    def save(self, x):\n        return x\n",
            "from app.ports import Store\n\n\nclass SqlStore(Store):\n    def save(self, x):\n        return [x]\n",
        )
        .build();
    let area = &node(&s, "app/shape.py#method:Shape.area").depends_on;
    assert_eq!(
        (area[0].node.as_str(), area[0].kind),
        ("app/shape.py#class:Shape", LinkKind::Member)
    );
    let save = &node(&s, "app/sql.py#method:SqlStore.save").depends_on;
    assert_eq!(
        (save[0].node.as_str(), save[0].kind),
        ("app/ports.py#method:Store.save", LinkKind::Inherits)
    );
    // The protocol is read before its implementation.
    assert_eq!(
        section_node_ids(&s, "thread: SqlStore.save"),
        [
            "app/ports.py#method:Store.save",
            "app/sql.py#method:SqlStore.save"
        ]
    );
}

/// Two changes and four test files: a fake, a direct user, one only named alike, one about nothing.
fn code_with_tests() -> Fixture {
    Fixture::new()
        .modified(
            "app/ports.py",
            "class Store:\n    def save(self, x):\n        raise NotImplementedError\n",
            "class Store:\n    def save(self, x):\n        raise NotImplementedError('save')\n",
        )
        .modified(
            "app/sql.py",
            "from app.ports import Store\n\n\nclass SqlStore(Store):\n    def save(self, x):\n        return x\n",
            "from app.ports import Store\n\n\nclass SqlStore(Store):\n    def save(self, x):\n        return [x]\n",
        )
        .modified(
            "app/api.py",
            "def get_status():\n    return 'ok'\n",
            "def get_status():\n    return 'fine'\n",
        )
        // A fake implementing the protocol.
        .modified(
            "tests/fakes.py",
            "from app.ports import Store\n\n\nclass FakeStore(Store):\n    def save(self, x):\n        return None\n",
            "from app.ports import Store\n\n\nclass FakeStore(Store):\n    def save(self, x):\n        return x\n",
        )
        // Uses the implementation directly.
        .modified(
            "tests/test_sql.py",
            "from app.sql import SqlStore\n\n\ndef test_save():\n    assert SqlStore().save(1) == 1\n",
            "from app.sql import SqlStore\n\n\ndef test_save():\n    assert SqlStore().save(1) == [1]\n",
        )
        // Reaches the endpoint over HTTP: only its name says what it tests.
        .modified(
            "tests/test_status.py",
            "def describe_get_status():\n    assert client.get('/status').text == 'ok'\n",
            "def describe_get_status():\n    assert client.get('/status').text == 'fine'\n",
        )
        .modified(
            "tests/test_misc.py",
            "def test_nothing():\n    assert True\n",
            "def test_nothing():\n    assert 1\n",
        )
}

#[test]
fn tests_follow_their_subject_and_the_rest_wait_at_the_end() {
    let s = code_with_tests().build();
    assert_eq!(
        sections(&s),
        [
            "thread: SqlStore.save",
            "thread: get_status",
            "tests: Tests"
        ]
    );
    assert_eq!(
        section_node_ids(&s, "thread: SqlStore.save"),
        [
            "app/ports.py#method:Store.save",
            "tests/fakes.py#method:FakeStore.save",
            "app/sql.py#method:SqlStore.save",
            "tests/test_sql.py#function:test_save",
        ]
    );
    assert_eq!(
        section_node_ids(&s, "thread: get_status"),
        [
            "app/api.py#function:get_status",
            "tests/test_status.py#function:describe_get_status",
        ]
    );
    assert_eq!(
        section_node_ids(&s, "tests: Tests"),
        ["tests/test_misc.py#function:test_nothing"]
    );
    assert!(node(&s, "tests/fakes.py#method:FakeStore.save").test);
}

#[test]
fn tests_can_all_be_read_last() {
    for direction in [Direction::DependenciesFirst, Direction::EntryPointsFirst] {
        let s = code_with_tests().build_with(&StructureOptions {
            direction,
            tests: TestPlacement::Last,
            ..Default::default()
        });
        assert_eq!(
            sections(&s),
            [
                "thread: SqlStore.save",
                "thread: get_status",
                "tests: Tests"
            ]
        );
        let mut thread = section_node_ids(&s, "thread: SqlStore.save");
        thread.sort_unstable();
        assert_eq!(
            thread,
            [
                "app/ports.py#method:Store.save",
                "app/sql.py#method:SqlStore.save",
            ]
        );
        // By path, the fakes among them.
        assert_eq!(
            section_node_ids(&s, "tests: Tests"),
            [
                "tests/fakes.py#method:FakeStore.save",
                "tests/test_misc.py#function:test_nothing",
                "tests/test_sql.py#function:test_save",
                "tests/test_status.py#function:describe_get_status",
            ]
        );
        assert_eq!(s.tests, TestPlacement::Last);
        // What a test uses is still linked.
        assert!(
            node(&s, "tests/test_sql.py#function:test_save")
                .depends_on
                .iter()
                .any(|link| link.node == "app/sql.py#method:SqlStore.save")
        );
    }
}

#[test]
fn a_repository_adds_its_own_test_globs() {
    let fixture = Fixture::new()
        .modified(
            "app/user.py",
            "def make_user():\n    return 1\n",
            "def make_user():\n    return 2\n",
        )
        .modified(
            "seed/factories.py",
            "from app.user import make_user\n\n\ndef user_factory():\n    return make_user()\n",
            "from app.user import make_user\n\n\ndef user_factory():\n    return [make_user()]\n",
        );
    let factory = "seed/factories.py#function:user_factory";
    assert!(!node(&fixture.build(), factory).test);
    let s = fixture.with_test_globs(&["seed/**"]);
    assert!(node(&s, factory).test);
    assert_eq!(
        section_node_ids(&s, "thread: make_user"),
        ["app/user.py#function:make_user", factory]
    );
}

#[test]
fn the_built_in_globs_know_the_common_ecosystems_tests() {
    let tests = TestMatcher::new(&[]).expect("the built-in globs compile");
    for path in [
        "tests/test_api.py",
        "web/src/App.test.tsx",
        "billing/invoice_test.go",
        "billing/testdata/invoice.golden",
        "src/test/java/com/acme/InvoiceTest.java",
        "src/test/kotlin/com/acme/InvoiceTest.kt",
        "Billing.Tests/InvoiceTests.cs",
        "test/Acme.Billing.UnitTests/FakeStore.cs",
        "tests/Unit/InvoiceTest.php",
    ] {
        assert!(tests.is_test(path), "{path}");
    }
    for path in [
        "src/main/java/com/acme/Invoice.java",
        "src/Billing/Invoice.cs",
        "billing/invoice.go",
        "app/Models/Invoice.php",
    ] {
        assert!(!tests.is_test(path), "{path}");
    }
}

#[test]
fn modules_are_python_modules_packages_and_apps() {
    assert_eq!(module_of("src/modules/payroll/domain/shift.py"), "payroll");
    assert_eq!(module_of("packages/core/src/schemas/shift.ts"), "core");
    assert_eq!(module_of("apps/web/src/routes/index.tsx"), "web");
    assert_eq!(module_of("tool/cli.py"), "tool");
    assert_eq!(module_of("README.md"), "(root)");
}

/// `app/pricing.py`'s module-level code (a constant other files read) uses its own classes, and
/// its classes and the constant are used across files: all three are new concepts.
fn pricing_fixture() -> Fixture {
    let pricing = |v: u32| {
        format!(
            "class RuleType:\n    FIXED = 'fixed'\n    RANGE = 'range{v}'\n\n\nclass Rule:\n    def __init__(self, kind):\n        self.kind = kind\n        self.version = {v}\n\n\nRULE_TYPES = [RuleType.FIXED, RuleType.RANGE, {v}]\n"
        )
    };
    let user = |name: &str, n: u32| {
        format!(
            "from app.pricing import RULE_TYPES, Rule, RuleType\n\n\ndef {name}_a():\n    return Rule(RuleType.FIXED), RULE_TYPES, {n}\n\n\ndef {name}_b():\n    return Rule(RuleType.RANGE), RULE_TYPES, {n}\n"
        )
    };
    Fixture::new()
        .modified("app/pricing.py", &pricing(1), &pricing(2))
        .modified("app/fees.py", &user("fee", 1), &user("fee", 2))
        .modified("app/quotes.py", &user("quote", 1), &user("quote", 2))
}

#[test]
fn a_files_module_level_step_comes_before_its_other_steps() {
    let s = pricing_fixture().build();
    let concepts = section_node_ids(&s, "concepts: New concepts");
    let at = |id: &str| {
        concepts
            .iter()
            .position(|c| c == id)
            .unwrap_or_else(|| panic!("{id} isn't a concept: {concepts:?}"))
    };
    // Its imports and constants sit at the top of the file: read before the classes below them,
    // although the constant uses one of them.
    assert!(at("app/pricing.py#module") < at("app/pricing.py#class:RuleType"));
    assert!(at("app/pricing.py#module") < at("app/pricing.py#method:Rule.__init__"));
}

#[test]
fn a_composition_comes_after_the_adoption_group_it_uses() {
    let site = |name: &str| {
        (
            format!("def {name}(x):\n    return str(x)\n"),
            format!("from lib.fmt import money\n\n\ndef {name}(x):\n    return money(x)\n"),
        )
    };
    let (a_old, a_new) = site("show_a");
    let (b_old, b_new) = site("show_b");
    let chain = |name: &str| {
        (
            format!(
                "def {name}_core():\n    return 1\n\n\ndef {name}():\n    return {name}_core()\n"
            ),
            format!(
                "def {name}_core():\n    return 2\n\n\ndef {name}():\n    return {name}_core() + 1\n"
            ),
        )
    };
    let (alpha_old, alpha_new) = chain("alpha");
    let (beta_old, beta_new) = chain("beta");
    let s = Fixture::new()
        .unchanged("lib/fmt.py", "def money(cents):\n    return f'{cents / 100:.2f}'\n")
        .modified("app/a.py", &a_old, &a_new)
        .modified("app/b.py", &b_old, &b_new)
        .modified("app/alpha.py", &alpha_old, &alpha_new)
        .modified("app/beta.py", &beta_old, &beta_new)
        .modified(
            "app/page.py",
            "from app.a import show_a\nfrom app.alpha import alpha\nfrom app.beta import beta\n\n\ndef page():\n    return show_a(1), alpha(), beta()\n",
            "from app.a import show_a\nfrom app.alpha import alpha\nfrom app.beta import beta\n\n\ndef page():\n    return [show_a(1), alpha(), beta()]\n",
        )
        .build();
    // The page composes two threads and one of the adoption group's sites: it's read once all
    // three have been.
    assert_eq!(
        sections(&s),
        [
            "thread: alpha",
            "thread: beta",
            "adoption: Adopting money",
            "composition: page"
        ]
    );
}

#[test]
fn an_adoption_groups_sites_come_in_dependency_order() {
    // Three files' module-level code starts using `money`; `app/a.py`'s also reads `app/b.py`'s.
    let s = Fixture::new()
        .unchanged("lib/fmt.py", "def money(cents):\n    return f'{cents / 100:.2f}'\n")
        .modified(
            "app/a.py",
            "from app.b import B_LABEL\n\nA_LABEL = str(1) + B_LABEL\n",
            "from app.b import B_LABEL\nfrom lib.fmt import money\n\nA_LABEL = money(1) + B_LABEL\n",
        )
        .modified(
            "app/b.py",
            "B_LABEL = str(2)\n",
            "from lib.fmt import money\n\nB_LABEL = money(2)\n",
        )
        .modified(
            "app/c.py",
            "C_LABEL = str(3)\n",
            "from lib.fmt import money\n\nC_LABEL = money(3)\n",
        )
        .build();
    let ids = section_node_ids(&s, "adoption: Adopting money");
    let at = |id: &str| {
        ids.iter()
            .position(|c| c == id)
            .unwrap_or_else(|| panic!("{id}: {ids:?}"))
    };
    assert!(at("app/b.py#module") < at("app/a.py#module"), "{ids:?}");
}

#[test]
fn file_level_changes_come_in_dependency_order() {
    // Two files change only at module level, adopting nothing; `app/a.py`'s reads `app/b.py`'s.
    let s = Fixture::new()
        .modified(
            "app/a.py",
            "from app.b import B\n\nA = B + 1\n",
            "from app.b import B\n\nA = B + 2\n",
        )
        .modified("app/b.py", "B = 1\n", "B = 2\n")
        .build();
    assert_eq!(
        section_node_ids(&s, "file-level: File-level changes"),
        ["app/b.py#module", "app/a.py#module"]
    );
}
