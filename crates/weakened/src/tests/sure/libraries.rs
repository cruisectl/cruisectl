//! Checks of Python that come from a library. They count only if the file surely has them
//! from there.

use super::*;

const FILE: &str = "test_p.py";

/// Files that differ in what stands above the test and in the code of the test.
fn files(expected: Say, cases: &[(&str, &str)]) {
    let source =
        |(top, code): &(&str, &str)| format!("{top}\n\ndef test_a():\n    b()\n    {code}\n");
    let cases: Vec<_> = cases.iter().map(|it| (expected, source(it))).collect();
    check_made(FILE, "test_a", &cases);
}

#[test]
fn checks_of_known_libraries_of_python_are_sure() {
    files(
        Runs,
        &[
            (
                "from numpy.testing import assert_equal",
                "assert_equal(1, b())",
            ),
            (
                "from numpy.testing import (\n    assert_,\n    assert_allclose,\n)",
                "assert_allclose(\n        1,\n        b(),\n    )",
            ),
            (
                "from numpy.testing import assert_, assert_equal",
                "assert_(b())",
            ),
            (
                "import numpy as np",
                "np.testing.assert_array_equal([1], b())",
            ),
            ("import numpy", "numpy.testing.assert_array_equal([1], b())"),
            (
                "import numpy.testing",
                "numpy.testing.assert_array_equal([1], b())",
            ),
            (
                "import numpy.testing as npt",
                "npt.assert_almost_equal(1, b())",
            ),
            (
                "from numpy import testing",
                "testing.assert_almost_equal(1, b())",
            ),
            (
                "from numpy import testing as npt",
                "npt.assert_almost_equal(1, b())",
            ),
            (
                "import pandas as pd",
                "pd.testing.assert_frame_equal(a, b())",
            ),
            (
                "import pandas.testing as pdt",
                "pdt.assert_series_equal(a, b())",
            ),
            (
                "import pandas._testing as tm",
                "tm.assert_index_equal(a, b())",
            ),
            (
                "from pandas.testing import assert_frame_equal",
                "assert_frame_equal(a, b())",
            ),
            (
                "from sklearn.utils._testing import assert_allclose",
                "assert_allclose(a, b())",
            ),
            // Other uses of the names change nothing.
            (
                "import numpy as np\nimport os\nx = pytest.importorskip('numpy')\n\nONE = np.array([1])",
                "x = np.zeros(1)\n    np.testing.assert_equal(ONE, x)",
            ),
            (
                "from numpy.testing import assert_equal",
                "for x in [1, 2]:\n        assert_equal(1, x)",
            ),
        ],
    );
}

#[test]
fn an_expected_failure_of_a_library_is_sure_only_with_its_code() {
    let top = "import pandas._testing as tm\nfrom numpy.testing import assert_raises, assert_raises_regex";
    files(
        Runs,
        &[
            (top, "with assert_raises(ValueError):\n        b()"),
            (
                top,
                "with assert_raises_regex(ValueError, 'no'):\n        b()",
            ),
            (top, "with assert_raises(ValueError) as why:\n        b()"),
        ],
    );
    files(
        Unsure,
        &[
            (top, "assert_raises(ValueError)"),
            (top, "assert_raises(ValueError, b)"),
            // It may expect nothing.
            (top, "with tm.assert_produces_warning(None):\n        b()"),
            (top, "with c(assert_raises(ValueError)):\n        b()"),
            (top, "with c(), assert_raises(ValueError):\n        b()"),
        ],
    );
    let equal = "from numpy.testing import assert_equal";
    files(Unsure, &[(equal, "with assert_equal(1, 2):\n        b()")]);
}

#[test]
fn a_check_that_may_not_be_the_one_of_the_library_is_a_doubt() {
    let call = "assert_equal(1, b())";
    files(
        Unsure,
        &[
            ("", call),
            ("from cards import assert_equal", call),
            ("from .testing import assert_equal", call),
            ("from .numpy.testing import assert_equal", call),
            ("from cards.numpy.testing import assert_equal", call),
            ("from numpy.testing.cards import assert_equal", call),
            ("from numpy.testing import *", call),
            (
                "from numpy.testing import assert_equals as assert_equal",
                call,
            ),
            ("from numpy.testing import assert_allclose", call),
            ("from pandas.testing import assert_equal", call),
            (
                "try:\n    from cards import assert_equal\nexcept ImportError:\n    from numpy.testing import assert_equal",
                call,
            ),
            (
                "try:\n    from numpy.testing import assert_equal\nexcept ImportError:\n    from cards import assert_equal",
                call,
            ),
            (
                "from numpy.testing import assert_equal\nfrom cards import *",
                call,
            ),
            (
                "from numpy.testing import assert_equal\nfrom a.b.c.d.e.f.g import assert_equal",
                call,
            ),
            (
                "from numpy.testing import assert_equal\nassert_equal = print",
                call,
            ),
            (
                "from numpy.testing import assert_equal\nassert_equal: int = print",
                call,
            ),
            (
                "from numpy.testing import assert_equal\nassert_equal, x = print, 1",
                call,
            ),
            (
                "from numpy.testing import assert_equal\nx, assert_equal = 1, print",
                call,
            ),
            (
                "from numpy.testing import assert_equal\ndef assert_equal(a, b): pass",
                call,
            ),
            (
                "from numpy.testing import assert_equal\nclass assert_equal(C): pass",
                call,
            ),
            (
                "from numpy.testing import assert_equal\nimport cards as assert_equal",
                call,
            ),
            (
                "from numpy.testing import assert_equal\ndel assert_equal",
                call,
            ),
            (
                "from numpy.testing import assert_equal\nsetattr(numpy.testing, 'assert_equal', print)",
                call,
            ),
            (
                "from numpy.testing import assert_equal\nmock.patch('test_p.assert_equal').start()",
                call,
            ),
        ],
    );
}

/// A new name changes nothing about what a check needs.
#[test]
fn a_renamed_check_of_a_library_is_the_same_check() {
    let raises = "from numpy.testing import assert_raises as ar";
    let regex = "from numpy.testing import assert_raises_regex as ar";
    let ok = "from numpy.testing import assert_ as ok";
    let equal = "from numpy.testing import assert_equal as assert_";
    files(
        Runs,
        &[
            (raises, "with ar(ValueError):\n        b()"),
            (regex, "with ar(ValueError, 'no'):\n        b()"),
            (ok, "ok(b() == 1, 'why')"),
            (equal, "assert_((1, 2), b())"),
        ],
    );
    files(
        Unsure,
        &[
            (raises, "ar(ValueError)"),
            (regex, "ar(ValueError, 'no')"),
            (ok, "ok((b() == 1, 'why'))"),
            (ok, "with ok(b()):\n        b()"),
        ],
    );
}

/// Somebody else can reach the module too, if a file gives the whole package away.
#[test]
fn a_check_that_is_set_on_anything_is_a_doubt() {
    let own = "import numpy as np\nimport numpy.testing as npt\nfrom numpy.testing import assert_equal as eq";
    for change in [
        "x = np\nx.testing.assert_equal = print",
        "x = np\ny = x.testing\ny.assert_equal = print",
        "getattr(np, 'testing').assert_equal = print",
        "vars(np)['testing'].assert_equal = print",
        "x = np\nx.testing.assert_equal, y = print, 1",
        "x = np\nfor x.testing.assert_equal in c: pass",
        "x = np\ndel x.testing.assert_equal",
    ] {
        let top = format!("{own}\n{change}");
        files(
            Unsure,
            &[(&top, "npt.assert_equal(1, b())"), (&top, "eq(1, b())")],
        );
        files(Runs, &[(&top, "npt.assert_allclose(1, b())")]);
    }
    let called = format!("{own}\nx = np\nx.testing.assert_equal(1, 1)");
    files(Runs, &[(&called, "npt.assert_equal(1, b())")]);
}

/// Whatever a file calls the module, it is the same one.
#[test]
fn a_check_that_changes_under_another_name_of_its_module_is_a_doubt() {
    let same = "import numpy as np\nimport numpy.testing as npt";
    let testing = "import numpy as np\nfrom numpy import testing";
    let equal = "from numpy.testing import assert_equal as eq\nimport numpy.testing as npt";
    let call = "np.testing.assert_equal(1, b())";
    let with = |top: &str, line: &str| format!("{top}\n{line}");
    let tops = [
        with(same, "npt.assert_equal = print"),
        with(same, "monkeypatch.setattr(npt, name, print)"),
        with(same, "x = npt\nx.assert_equal = print"),
        with(testing, "testing.assert_equal = print"),
        with(testing, "vars(testing).update(assert_equal=print)"),
        with("import numpy as np, numpy", "numpy.testing = c()"),
        with(
            "import numpy as np, numpy",
            "numpy.testing.assert_equal = print",
        ),
        with("import numpy as np, numpy", "c(numpy)"),
        with(
            "import numpy as np",
            "mock.patch('test_p.np.testing').start()",
        ),
    ];
    let cases: Vec<_> = tops.iter().map(|top| (top.as_str(), call)).collect();
    files(Unsure, &cases);
    let own = with(equal, "npt.assert_equal = print");
    files(Unsure, &[(&own, "eq(1, b())")]);
    // Another check, and another module, stay what they are.
    let other = with(same, "npt.assert_allclose = print");
    let pandas = with(same, "import pandas.testing as pdt\nc(pdt)");
    let whole = with(same, "x = getattr(np, name)");
    let through = "npt.assert_equal(1, b())";
    files(Runs, &[(&whole, through)]);
    files(Unsure, &[(&whole, call)]);
    let text = with(same, "'This is only testing.'");
    let given = with(same, "c(owner=npt)\nx = npt.assert_allclose(1, 1)");
    files(
        Runs,
        &[
            (&other, call),
            (&pandas, call),
            (&given, call),
            (&text, call),
        ],
    );
}

/// `case Card(owner=np):` gives `np` a new value.
#[test]
fn a_module_that_a_pattern_binds_is_a_doubt() {
    let pattern = |import: &str, name: &str, case: &str| {
        format!(
            "{import}\nmatch card:\n    case {}: pass",
            case.replace('_', name)
        )
    };
    let all = [
        "Card(owner=_)",
        "Card(a=_, b=1)",
        "[Card(owner=_), 1]",
        "Bank() | Card(owner=_)",
    ];
    for case in all {
        let numpy = pattern("import numpy as np", "np", case);
        files(Unsure, &[(&numpy, "np.testing.assert_equal(1, b())")]);
        let pytest = pattern("import pytest", "pytest", case);
        files(Unsure, &[(&pytest, "pytest.fail('no')")]);
    }
    files(
        Runs,
        &[
            ("import pytest\nx = Card(owner=pytest)", "pytest.fail('no')"),
            (
                "import numpy as np\ncase = 1\nx = Card(owner=np)",
                "np.testing.assert_equal(1, b())",
            ),
        ],
    );
}

/// `assert_((paid, "why"))` is always true, as `assert (paid, "why")` is.
#[test]
fn a_check_that_is_given_a_pair_checks_nothing() {
    let top = "from numpy.testing import assert_, assert_equal";
    files(
        Unsure,
        &[
            (top, "assert_((b() == 1, 'why'))"),
            (top, "assert_(((b() == 1, 'why')))"),
            (top, "assert_((b() == 1, 'why'), 'why')"),
            (top, "assert_(val=(b() == 1, 'why'))"),
            (top, "assert_(msg='why', val=((b() == 1, 'why')))"),
            (top, "assert (b() == 1, 'why')"),
            (top, "assert ((b() == 1, 'why'))"),
        ],
    );
    files(
        Runs,
        &[
            (top, "assert_((b() == 1), 'why')"),
            (top, "assert_(b(1, 2))"),
            (top, "assert_(val=(b() == 1), msg='why')"),
            (top, "assert_((1, 2) == b())"),
            (top, "assert ((b(1, 2)))"),
            (top, "assert_equal((1, 2), b())"),
        ],
    );
}

#[test]
fn a_check_of_a_library_that_may_not_run_is_a_doubt() {
    let top = "from numpy.testing import assert_equal";
    let codes = [
        "assert_equal(1, b()) if c else None",
        "assert_equal",
        "x = assert_equal(1, b())",
        "c(assert_equal(1, b()))",
        "c.assert_equal(1, b())",
        "lambda: assert_equal(1, b())",
        "if c:\n        assert_equal(1, b())",
        "with c:\n        assert_equal(1, b())",
        "if c:\n        return\n    assert_equal(1, b())",
    ];
    files(Unsure, &codes.map(|code| (top, code)));
}

#[test]
fn a_module_that_may_be_another_one_is_a_doubt() {
    let call = "np.testing.assert_equal(1, b())";
    files(
        Unsure,
        &[
            ("", call),
            ("import cards as np", call),
            ("import numpy.cards as np", call),
            ("import cards.numpy as np", call),
            ("from cards import numpy as np", call),
            ("import numpy as np\nimport cards as np", call),
            ("import numpy as np\nfrom cards import *", call),
            ("import numpy as np\nnp = c()", call),
            ("import numpy as np\nx = np = c()", call),
            ("import numpy as np\nCard(owner=np or c())", call),
            ("import numpy as np\nx = np, 1", call),
            ("import numpy as np\nnp.testing = c()", call),
            ("import numpy as np\nnp.testing, x = c(), 1", call),
            ("import numpy as np\nnp.testing.assert_equal = print", call),
            (
                "import numpy as np\nnp.testing.assert_equal, x = print, 1",
                call,
            ),
            ("import numpy as np\nsetattr(np.testing, name, print)", call),
            ("import numpy as np\ndef c(np): pass", call),
            ("import numpy as np\nfor np in c: pass", call),
            ("import numpy as np\nmock.patch('test_p.np').start()", call),
            (
                "import numpy as np\nmock.patch('numpy.testing.assert_equal').start()",
                call,
            ),
            (
                "import numpy as np\nmock.patch('numpy.testing').start()",
                call,
            ),
            ("import numpy as np", "np.testing.assert_cards(1, b())"),
            ("import numpy as np", "np.assert_equal(1, b())"),
            (
                "import numpy as np",
                "np.testing.cards.assert_equal(1, b())",
            ),
            ("import numpy as np", "c.np.testing.assert_equal(1, b())"),
            ("import numpy as np", "np.testing[0].assert_equal(1, b())"),
            ("import numpy as np", "np().testing.assert_equal(1, b())"),
            (
                "import numpy.testing as npt",
                "npt.testing.assert_equal(1, b())",
            ),
            ("import pandas as pd", "pd.assert_frame_equal(1, b())"),
        ],
    );
    let part = "import sklearn.utils._testing\nmock.patch('sklearn.utils', fake).start()";
    files(
        Unsure,
        &[(part, "sklearn.utils._testing.assert_allclose(1, b())")],
    );
    let given =
        "import numpy as np\n\n@given(np)\ndef test_a(np):\n    np.testing.assert_equal(1, 2)\n";
    check(FILE, "test_a", &[(Unsure, given)]);
}
