use super::*;

fn col(name: &str, kind: Kind) -> Column {
    Column { name: name.to_owned(), kind }
}

/// Feature(Feature s, Level i, Title S), Component(Component s, Directory_ s,
/// Attributes i), FeatureComponents(Feature_ s, Component_ s),
/// Binary(Name s, Data V).
fn schema(table: &str) -> Option<Vec<Column>> {
    use Kind::*;
    Some(match table {
        "Feature" => vec![col("Feature", Str), col("Level", Int), col("Title", Str)],
        "Component" => vec![col("Component", Str), col("Directory_", Str), col("Attributes", Int)],
        "FeatureComponents" => vec![col("Feature_", Str), col("Component_", Str)],
        "Binary" => vec![col("Name", Str), col("Data", Stream)],
        _ => return None,
    })
}

fn s(v: &str) -> Value {
    Value::Str(v.to_owned())
}

fn tables(names: &[String]) -> Vec<Vec<Vec<Value>>> {
    names
        .iter()
        .map(|n| match n.as_str() {
            "Feature" => vec![
                vec![s("Main"), Value::Int(1), s("Main feature")],
                vec![s("Docs"), Value::Int(3), Value::Null],
                vec![s("Tools"), Value::Int(200), s("Tools")],
            ],
            "Component" => vec![
                vec![s("Core"), s("INSTALLDIR"), Value::Int(0)],
                vec![s("Help"), s("DOCDIR"), Value::Int(4)],
                vec![s("Cli"), s("INSTALLDIR"), Value::Null],
            ],
            "FeatureComponents" => vec![
                vec![s("Main"), s("Core")],
                vec![s("Docs"), s("Help")],
                vec![s("Tools"), s("Cli")],
                vec![s("Tools"), s("Core")],
            ],
            "Binary" => vec![vec![s("Icon"), Value::Binary], vec![s("Empty"), Value::Null]],
            _ => unreachable!(),
        })
        .collect()
}

/// The selected values of every row `sql` answers with `params`.
fn run(sql: &str, params: &[Value]) -> Vec<Vec<Value>> {
    let plan = prepare(sql, &schema).unwrap_or_else(|e| panic!("{sql}: {e:?}"));
    let data = tables(&plan.tables);
    let refs: Vec<&[Vec<Value>]> = data.iter().map(Vec::as_slice).collect();
    let rows = plan.execute(&refs, params).unwrap();
    (0..rows.len())
        .map(|i| plan.output.iter().map(|r| data[r.table][rows.get(i)[r.table] as usize][r.column].clone()).collect())
        .collect()
}

fn bad(sql: &str) -> Bad {
    prepare(sql, &schema).expect_err(sql)
}

#[test]
fn star_selects_every_column_in_table_order() {
    let rows = run("SELECT * FROM `Feature`", &[]);
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[1], vec![s("Docs"), Value::Int(3), Value::Null]);
}

#[test]
fn names_are_bare_or_in_backticks_and_keywords_any_case() {
    for sql in [
        "SELECT `Feature`, `Level` FROM `Feature` WHERE `Level` = 3",
        "select Feature, Level from Feature where Level = 3",
        "SeLeCt `Feature`.`Feature`, Feature.Level FROM Feature WHERE `Feature`.`Level`=3",
    ] {
        assert_eq!(run(sql, &[]), vec![vec![s("Docs"), Value::Int(3)]], "{sql}");
    }
}

#[test]
fn table_and_column_names_are_case_sensitive() {
    assert_eq!(bad("SELECT * FROM `feature`"), Bad::NoTable);
    assert_eq!(bad("SELECT `level` FROM `Feature`"), Bad::NoColumn);
}

#[test]
fn integer_comparisons() {
    let keys = |sql: &str| -> Vec<Value> { run(sql, &[]).into_iter().map(|r| r[0].clone()).collect() };
    assert_eq!(keys("SELECT `Feature` FROM `Feature` WHERE `Level` > 1"), [s("Docs"), s("Tools")]);
    assert_eq!(keys("SELECT `Feature` FROM `Feature` WHERE `Level` <= 3"), [s("Main"), s("Docs")]);
    assert_eq!(keys("SELECT `Feature` FROM `Feature` WHERE `Level` <> 3"), [s("Main"), s("Tools")]);
    assert_eq!(keys("SELECT `Feature` FROM `Feature` WHERE `Level` >= -5 AND `Level` < 200"), [s("Main"), s("Docs")]);
}

#[test]
fn strings_compare_only_equal_or_not() {
    assert_eq!(run("SELECT `Level` FROM `Feature` WHERE `Feature` = 'Tools'", &[]), [[Value::Int(200)]]);
    assert_eq!(run("SELECT `Level` FROM `Feature` WHERE `Feature` <> 'Tools'", &[]).len(), 2);
    assert_eq!(bad("SELECT * FROM `Feature` WHERE `Feature` < 'Tools'"), Bad::Type);
    assert_eq!(bad("SELECT * FROM `Feature` WHERE `Feature` >= ?"), Bad::Type);
}

#[test]
fn a_string_has_no_escapes() {
    // Backslashes are a path's, not escapes; a doubled quote is no MSI
    // escape either, so it does not parse as one string here.
    let plan = prepare("SELECT * FROM `Component` WHERE `Directory_` = 'C:\\dir\\'", &schema).unwrap();
    assert_eq!(plan.filter, Some(Cond::Compare(Ref { table: 0, column: 1 }, Op::Eq, Operand::Str("C:\\dir\\".into()))));
}

#[test]
fn constants_must_match_the_column_type() {
    assert_eq!(bad("SELECT * FROM `Feature` WHERE `Level` = 'x'"), Bad::Type);
    assert_eq!(bad("SELECT * FROM `Feature` WHERE `Feature` = 1"), Bad::Type);
    assert_eq!(bad("SELECT * FROM `Feature` WHERE `Level` = 1.5"), Bad::Syntax);
    assert_eq!(bad("SELECT * FROM `Feature` WHERE `Level` = 99999999999"), Bad::Syntax);
}

#[test]
fn null_only_through_is_null() {
    assert_eq!(run("SELECT `Feature` FROM `Feature` WHERE `Title` IS NULL", &[]), [[s("Docs")]]);
    assert_eq!(run("SELECT `Feature` FROM `Feature` WHERE `Title` IS NOT NULL", &[]).len(), 2);
    // A null value is unequal and equal to nothing.
    assert_eq!(run("SELECT `Feature` FROM `Feature` WHERE `Title` <> 'Tools'", &[]), [[s("Main")]]);
    assert_eq!(run("SELECT `Component` FROM `Component` WHERE `Attributes` <> 4", &[]), [[s("Core")]]);
    assert_eq!(bad("SELECT * FROM `Feature` WHERE `Title` = NULL"), Bad::Syntax);
}

#[test]
fn streams_are_only_tested_for_null() {
    assert_eq!(run("SELECT `Name` FROM `Binary` WHERE `Data` IS NOT NULL", &[]), [[s("Icon")]]);
    assert_eq!(bad("SELECT * FROM `Binary` WHERE `Data` = ?"), Bad::Type);
}

#[test]
fn markers_take_their_values_in_text_order() {
    let sql = "SELECT `Feature` FROM `Feature` WHERE `Level` > ? AND `Feature` <> ?";
    assert_eq!(prepare(sql, &schema).unwrap().markers, 2);
    assert_eq!(run(sql, &[Value::Int(1), s("Tools")]), [[s("Docs")]]);
    // A marker value of the wrong type, or null, matches nothing.
    assert!(run(sql, &[s("1"), s("Tools")]).is_empty());
    assert!(run("SELECT * FROM `Feature` WHERE `Feature` = ?", &[Value::Null]).is_empty());
    assert_eq!(run("SELECT `Level` FROM `Feature` WHERE `Feature` = ?", &[s("Main")]), [[Value::Int(1)]]);
}

#[test]
fn and_or_and_parentheses() {
    let sql = "SELECT `Feature` FROM `Feature` WHERE (`Level` = 1 OR `Level` = 200) AND `Title` IS NOT NULL";
    assert_eq!(run(sql, &[]), [[s("Main")], [s("Tools")]]);
    let sql = "SELECT `Feature` FROM `Feature` WHERE `Level` = 1 OR `Level` = 200 AND `Feature` = 'Docs'";
    assert_eq!(run(sql, &[]), [[s("Main")]]);
}

#[test]
fn a_comma_join_with_column_equality() {
    let sql = "SELECT `Feature_`, `Component`.`Component`, `Directory_` FROM `FeatureComponents`, `Component` \
               WHERE `FeatureComponents`.`Component_` = `Component`.`Component` AND `Feature_` = 'Tools'";
    assert_eq!(
        run(sql, &[]),
        [vec![s("Tools"), s("Cli"), s("INSTALLDIR")], vec![s("Tools"), s("Core"), s("INSTALLDIR")]]
    );
}

#[test]
fn a_three_table_join_without_an_index_on_the_first() {
    let sql = "SELECT `Feature`.`Feature`, `Component`, `Level` FROM `Feature`, `FeatureComponents`, `Component` \
               WHERE `Component`.`Component` = `FeatureComponents`.`Component_` \
               AND `FeatureComponents`.`Feature_` = `Feature`.`Feature` AND `Level` < 100";
    assert_eq!(run(sql, &[]), [vec![s("Main"), s("Core"), Value::Int(1)], vec![s("Docs"), s("Help"), Value::Int(3)]]);
}

#[test]
fn a_join_without_a_condition_is_every_pair() {
    assert_eq!(run("SELECT `Feature`, `Name` FROM `Feature`, `Binary`", &[]).len(), 6);
}

#[test]
fn an_unqualified_name_two_tables_have_is_ambiguous() {
    // Feature has `Feature`; FeatureComponents has `Feature_`, so this one
    // resolves; Component and FeatureComponents share none.
    assert_eq!(run("SELECT `Feature` FROM `Feature`, `Binary` WHERE `Name` = 'Icon'", &[]).len(), 3);
    let both = |t: &str| -> Option<Vec<Column>> {
        if t == "A" || t == "B" { Some(vec![col("Key", Kind::Str)]) } else { None }
    };
    assert_eq!(prepare("SELECT `Key` FROM `A`, `B`", &both), Err(Bad::Ambiguous));
    assert!(prepare("SELECT `A`.`Key` FROM `A`, `B`", &both).is_ok());
}

#[test]
fn order_by_integers_ascend_and_strings_group() {
    let sql = "SELECT `Feature_`, `Component_` FROM `FeatureComponents` ORDER BY `Component_`";
    // Core first (its first row comes first), then Help, then Cli.
    assert_eq!(
        run(sql, &[]),
        [
            vec![s("Main"), s("Core")],
            vec![s("Tools"), s("Core")],
            vec![s("Docs"), s("Help")],
            vec![s("Tools"), s("Cli")]
        ]
    );
    let sql = "SELECT `Component` FROM `Component` ORDER BY `Attributes`";
    assert_eq!(run(sql, &[]), [[s("Cli")], [s("Core")], [s("Help")]]);
    let sql = "SELECT `Feature` FROM `Feature` ORDER BY `Title`, `Level`";
    assert_eq!(run(sql, &[]), [[s("Docs")], [s("Main")], [s("Tools")]]);
}

#[test]
fn distinct_keeps_the_first_of_equal_rows() {
    let sql = "SELECT DISTINCT `Feature_` FROM `FeatureComponents`";
    assert_eq!(run(sql, &[]), [[s("Main")], [s("Docs")], [s("Tools")]]);
    let sql = "SELECT DISTINCT `Directory_` FROM `Component` ORDER BY `Directory_`";
    assert_eq!(run(sql, &[]), [[s("INSTALLDIR")], [s("DOCDIR")]]);
}

#[test]
fn everything_outside_the_form_is_refused() {
    for sql in [
        "",
        "SELECT",
        "SELECT * FROM `Feature`; SELECT * FROM `Feature`",
        "DELETE FROM `Feature`",
        "INSERT INTO `Feature` (`Feature`) VALUES ('x')",
        "UPDATE `Feature` SET `Level` = 1",
        "CREATE TABLE `T` (`A` SHORT)",
        "DROP TABLE `Feature`",
        "SELECT * FROM `Feature` LIMIT 1",
        "SELECT * FROM `Feature` ORDER BY `Level` DESC",
        "SELECT COUNT(*) FROM `Feature`",
        "SELECT `Level` + 1 FROM `Feature`",
        "SELECT `Level` AS l FROM `Feature`",
        "SELECT 1 FROM `Feature`",
        "SELECT 'x' FROM `Feature`",
        "SELECT * FROM `Feature` f",
        "SELECT * FROM `Feature` JOIN `Component` ON 1 = 1",
        "SELECT * FROM (SELECT * FROM `Feature`)",
        "SELECT * FROM `Feature` WHERE `Feature` LIKE 'M%'",
        "SELECT * FROM `Feature` WHERE NOT `Level` = 1",
        "SELECT * FROM `Feature` WHERE 1 = `Level`",
        "SELECT * FROM `Feature` WHERE `Level`",
        "SELECT * FROM `Feature` WHERE `Level` = $1",
        "SELECT * FROM \"Feature\"",
        "SELECT * FROM [Feature]",
        "SELECT * FROM `Feature` GROUP BY `Level`",
        "SELECT * FROM `Feature` UNION SELECT * FROM `Feature`",
        "WITH x AS (SELECT * FROM `Feature`) SELECT * FROM x",
        "SELECT DISTINCT ON (`Level`) * FROM `Feature`",
        "SELECT * FROM `Feature` WHERE `Feature`.`Feature`.`Feature` = 'x'",
    ] {
        assert_eq!(prepare(sql, &schema).map(|_| ()), Err(Bad::Syntax), "{sql}");
    }
}

#[test]
fn columns_are_compared_only_for_equality_and_same_type() {
    let sql = "SELECT * FROM `Feature`, `FeatureComponents` WHERE `Feature` <> `Feature_`";
    assert_eq!(bad(sql), Bad::Syntax);
    let sql = "SELECT * FROM `Feature`, `Component` WHERE `Level` = `Component`";
    assert_eq!(bad(sql), Bad::Type);
}

#[test]
fn a_table_twice_or_absent() {
    assert_eq!(bad("SELECT * FROM `Feature`, `Feature`"), Bad::NoTable);
    assert_eq!(bad("SELECT * FROM `Nope`"), Bad::NoTable);
    assert_eq!(bad("SELECT `Nope`.`Level` FROM `Feature`"), Bad::NoColumn);
}

#[test]
fn at_most_thirty_two_operations() {
    let ops = |n: usize| (0..n).map(|i| format!("`Level` <> {i}")).collect::<Vec<_>>().join(" AND ");
    assert!(prepare(&format!("SELECT * FROM `Feature` WHERE {}", ops(32)), &schema).is_ok());
    assert_eq!(bad(&format!("SELECT * FROM `Feature` WHERE {}", ops(33))), Bad::TooManyOperations);
}

#[test]
fn deep_nesting_is_refused_not_a_stack_overflow() {
    let sql = format!("SELECT * FROM `Feature` WHERE {}`Level` = 1{}", "(".repeat(19), ")".repeat(19));
    assert!(prepare(&sql, &schema).is_ok());
    let sql = format!("SELECT * FROM `Feature` WHERE {}`Level` = 1{}", "(".repeat(10_000), ")".repeat(10_000));
    assert_eq!(bad(&sql), Bad::Syntax);
}

#[test]
fn a_join_past_the_row_limit_is_refused() {
    let plan = prepare("SELECT * FROM `FeatureComponents`, `Component`", &schema).unwrap();
    let big: Vec<Vec<Value>> = (0..5000).map(|i| vec![s(&i.to_string()), s("c")]).collect();
    let other: Vec<Vec<Value>> =
        (0..(MAX_RESULT_ROWS / 5000 + 1)).map(|_| vec![s("c"), s("d"), Value::Int(0)]).collect();
    assert_eq!(plan.execute(&[&big, &other], &[]), Err(TooLarge));
}
