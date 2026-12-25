//! Windows Installer SQL for `msi.dll`'s views (D923): a SELECT parsed by
//! `sqlparser`, checked against the package's tables, then run over their
//! rows.
//!
//! The form is Microsoft's ("SQL Syntax", Windows Installer):
//! `SELECT [DISTINCT] {column-list} FROM {table-list} [WHERE
//! {operation-list}] [ORDER BY {column-list}]`. The column list is `*` or
//! names; the table list is comma-separated, an inner join whose
//! condition is a `column = column` operation. The operations are
//! `column = column`, `column op constant`, `column op ?` (op one of `=`
//! `<>` `>` `<` `>=` `<=`; strings only `=` and `<>`), `column IS NULL`
//! and `column IS NOT NULL`, joined by AND and OR with parentheses, at most
//! 32 of them. Anything else is refused: this module never guesses what a
//! query outside the form means.
//!
//! The one other statement is ``ALTER TABLE `table` HOLD`` and `FREE`
//! (D1197), which keep temporary rows in memory and let them go. The rows
//! here live until the package closes, so both do nothing.

use std::collections::HashMap;

use sqlparser::ast::{
    BinaryOperator, Distinct, Expr, GroupByExpr, Ident, ObjectNamePart, OrderByKind, Query, Select, SelectFlavor,
    SelectItem, SetExpr, Statement, TableFactor, UnaryOperator, Value as SqlValue, WildcardAdditionalOptions,
};
use sqlparser::dialect::GenericDialect;
use sqlparser::parser::Parser;

use crate::Value;

/// The documented limit on a WHERE clause's operations.
pub const MAX_OPERATIONS: usize = 32;
/// The parser's nesting limit. sqlparser's frames are large: at 24 it
/// parses 19 nested parentheses and refuses 20 within a 2 MiB stack in a
/// debug build, while 64 overflowed that stack at 60 (measured
/// 2026-12-15). A flat AND or OR chain of the documented 32 operations
/// does not nest.
const RECURSION_LIMIT: usize = 24;
/// The most rows one view answers; a larger join is refused rather than
/// exhausting the host's memory (inferred: Windows documents no limit).
pub const MAX_RESULT_ROWS: usize = 1 << 22;

/// A column's type, as far as a query cares.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Int,
    Str,
    /// A binary stream column: only IS NULL and IS NOT NULL apply.
    Stream,
}

/// One column of a table, for [`prepare`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Column {
    pub name: String,
    pub kind: Kind,
}

/// Why a query was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bad {
    /// Not of the documented form, or not a single SELECT.
    Syntax,
    /// A table the package does not have (or named twice).
    NoTable,
    /// A column no table in the list has.
    NoColumn,
    /// An unqualified column that more than one table has (inferred).
    Ambiguous,
    /// An operation on the wrong type: a string with an order operator,
    /// a stream compared, an integer column with a string constant
    /// (inferred), or two columns of different types.
    Type,
    /// More than [`MAX_OPERATIONS`] operations.
    TooManyOperations,
}

/// A column of one of the query's tables.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ref {
    /// Its index in [`Plan::tables`].
    pub table: usize,
    pub column: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

#[derive(Clone, Debug, PartialEq)]
enum Operand {
    Column(Ref),
    Int(i32),
    Str(String),
    /// The `n`th `?`, counted from 0 in the text's order.
    Marker(usize),
}

#[derive(Clone, Debug, PartialEq)]
enum Cond {
    And(Box<Cond>, Box<Cond>),
    Or(Box<Cond>, Box<Cond>),
    Compare(Ref, Op, Operand),
    IsNull(Ref, bool),
}

/// A prepared query.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    /// The FROM tables, in the text's order; none for ALTER TABLE.
    pub tables: Vec<String>,
    /// The selected columns, in order.
    pub output: Vec<Ref>,
    /// How many `?` markers [`Plan::execute`] needs values for.
    pub markers: usize,
    filter: Option<Cond>,
    order: Vec<Ref>,
    distinct: bool,
    /// Each table's column types, by [`Ref`].
    kinds: Vec<Vec<Kind>>,
}

/// Parse and check `sql` against the tables `schema` describes.
pub fn prepare(sql: &str, schema: &dyn Fn(&str) -> Option<Vec<Column>>) -> Result<Plan, Bad> {
    if let Some(table) = held_table(sql) {
        schema(table).ok_or(Bad::NoTable)?;
        return Ok(Plan {
            tables: Vec::new(),
            output: Vec::new(),
            markers: 0,
            filter: None,
            order: Vec::new(),
            distinct: false,
            kinds: Vec::new(),
        });
    }
    let dialect = GenericDialect {};
    let statements = Parser::new(&dialect)
        .with_recursion_limit(RECURSION_LIMIT)
        .try_with_sql(sql)
        .and_then(|mut p| p.parse_statements())
        .map_err(|_| Bad::Syntax)?;
    let [Statement::Query(query)] = statements.as_slice() else { return Err(Bad::Syntax) };
    let select = plain_query(query)?;
    let distinct = match &select.distinct {
        None => false,
        Some(Distinct::Distinct) => true,
        Some(_) => return Err(Bad::Syntax),
    };
    plain_select(select)?;

    // The table list.
    let mut tables = Vec::new();
    let mut columns = Vec::new();
    for t in &select.from {
        if !t.joins.is_empty() {
            return Err(Bad::Syntax);
        }
        let name = plain_table(&t.relation)?;
        if tables.contains(&name) {
            return Err(Bad::NoTable);
        }
        columns.push(schema(&name).ok_or(Bad::NoTable)?);
        tables.push(name);
    }
    if tables.is_empty() {
        return Err(Bad::Syntax);
    }
    let names = Names { tables: &tables, columns: &columns };

    // The column list.
    let mut output = Vec::new();
    for item in &select.projection {
        match item {
            SelectItem::Wildcard(options) if plain_wildcard(options) => {
                for (table, cols) in columns.iter().enumerate() {
                    output.extend((0..cols.len()).map(|column| Ref { table, column }));
                }
            }
            SelectItem::UnnamedExpr(e) => output.push(names.column(e)?),
            _ => return Err(Bad::Syntax),
        }
    }

    // WHERE.
    let mut markers = 0;
    let mut operations = 0;
    let filter = match &select.selection {
        None => None,
        Some(e) => Some(names.condition(e, &mut markers, &mut operations)?),
    };
    if operations > MAX_OPERATIONS {
        return Err(Bad::TooManyOperations);
    }

    // ORDER BY.
    let mut order = Vec::new();
    if let Some(by) = &query.order_by {
        if by.interpolate.is_some() {
            return Err(Bad::Syntax);
        }
        let OrderByKind::Expressions(list) = &by.kind else { return Err(Bad::Syntax) };
        for o in list {
            if o.options.sort.is_some() || o.options.nulls_first.is_some() || o.with_fill.is_some() {
                return Err(Bad::Syntax);
            }
            order.push(names.column(&o.expr)?);
        }
    }

    let kinds = columns.iter().map(|cols| cols.iter().map(|c| c.kind).collect()).collect();
    Ok(Plan { tables, output, markers, filter, order, distinct, kinds })
}

/// The table of `ALTER TABLE {table} HOLD` or `FREE`; `None` for any other
/// statement, the ALTER TABLE that adds a column included.
fn held_table(sql: &str) -> Option<&str> {
    let words: Vec<&str> = sql.split_ascii_whitespace().collect();
    let [alter, table, name, what] = words[..] else { return None };
    let is = |word: &str, keyword: &str| word.eq_ignore_ascii_case(keyword);
    if !is(alter, "ALTER") || !is(table, "TABLE") || !(is(what, "HOLD") || is(what, "FREE")) {
        return None;
    }
    let bare = name.strip_prefix('`').and_then(|n| n.strip_suffix('`')).unwrap_or(name);
    (!bare.is_empty() && !bare.contains('`')).then_some(bare)
}

/// The SELECT of a query that has nothing else.
fn plain_query(q: &Query) -> Result<&Select, Bad> {
    let plain = q.with.is_none()
        && q.limit_clause.is_none()
        && q.fetch.is_none()
        && q.locks.is_empty()
        && q.for_clause.is_none()
        && q.settings.is_none()
        && q.format_clause.is_none()
        && q.pipe_operators.is_empty();
    match q.body.as_ref() {
        SetExpr::Select(s) if plain => Ok(s),
        _ => Err(Bad::Syntax),
    }
}

/// A SELECT with no clause outside the documented form.
fn plain_select(s: &Select) -> Result<(), Bad> {
    let no_group = matches!(&s.group_by, GroupByExpr::Expressions(e, m) if e.is_empty() && m.is_empty());
    let plain = s.optimizer_hints.is_empty()
        && s.select_modifiers.is_none()
        && s.top.is_none()
        && s.exclude.is_none()
        && s.into.is_none()
        && s.lateral_views.is_empty()
        && s.prewhere.is_none()
        && s.connect_by.is_empty()
        && no_group
        && s.cluster_by.is_empty()
        && s.distribute_by.is_empty()
        && s.sort_by.is_empty()
        && s.having.is_none()
        && s.named_window.is_empty()
        && s.qualify.is_none()
        && s.value_table_mode.is_none()
        && s.flavor == SelectFlavor::Standard;
    if plain { Ok(()) } else { Err(Bad::Syntax) }
}

fn plain_wildcard(o: &WildcardAdditionalOptions) -> bool {
    o.opt_ilike.is_none()
        && o.opt_exclude.is_none()
        && o.opt_except.is_none()
        && o.opt_replace.is_none()
        && o.opt_rename.is_none()
        && o.opt_alias.is_none()
}

/// A bare table name: one identifier, no alias, hints or arguments.
fn plain_table(t: &TableFactor) -> Result<String, Bad> {
    let TableFactor::Table {
        name,
        alias,
        args,
        with_hints,
        version,
        with_ordinality,
        partitions,
        json_path,
        sample,
        index_directives,
        inheritance,
    } = t
    else {
        return Err(Bad::Syntax);
    };
    let plain = alias.is_none()
        && args.is_none()
        && with_hints.is_empty()
        && version.is_none()
        && !with_ordinality
        && partitions.is_empty()
        && json_path.is_none()
        && sample.is_none()
        && index_directives.is_empty()
        && inheritance.is_none();
    match name.0.as_slice() {
        [ObjectNamePart::Identifier(id)] if plain => Ok(ident(id)?.to_owned()),
        _ => Err(Bad::Syntax),
    }
}

/// An identifier's text: bare, or in backticks. Double quotes and
/// brackets are not MSI SQL.
fn ident(id: &Ident) -> Result<&str, Bad> {
    match id.quote_style {
        None | Some('`') => Ok(&id.value),
        Some(_) => Err(Bad::Syntax),
    }
}

/// Name resolution over the FROM tables.
struct Names<'a> {
    tables: &'a [String],
    columns: &'a [Vec<Column>],
}

impl Names<'_> {
    /// `column` or `table.column`.
    fn column(&self, e: &Expr) -> Result<Ref, Bad> {
        match e {
            Expr::Identifier(c) => {
                let name = ident(c)?;
                let mut found = None;
                for (table, cols) in self.columns.iter().enumerate() {
                    if let Some(column) = cols.iter().position(|c| c.name == name) {
                        if found.is_some() {
                            return Err(Bad::Ambiguous);
                        }
                        found = Some(Ref { table, column });
                    }
                }
                found.ok_or(Bad::NoColumn)
            }
            Expr::CompoundIdentifier(parts) => {
                let [t, c] = parts.as_slice() else { return Err(Bad::Syntax) };
                let (t, c) = (ident(t)?, ident(c)?);
                let table = self.tables.iter().position(|n| n == t).ok_or(Bad::NoColumn)?;
                let column = self.columns[table].iter().position(|col| col.name == c).ok_or(Bad::NoColumn)?;
                Ok(Ref { table, column })
            }
            _ => Err(Bad::Syntax),
        }
    }

    fn kind(&self, r: Ref) -> Kind {
        self.columns[r.table][r.column].kind
    }

    fn condition(&self, e: &Expr, markers: &mut usize, operations: &mut usize) -> Result<Cond, Bad> {
        match e {
            Expr::Nested(inner) => self.condition(inner, markers, operations),
            Expr::BinaryOp { left, op: BinaryOperator::And, right } => Ok(Cond::And(
                Box::new(self.condition(left, markers, operations)?),
                Box::new(self.condition(right, markers, operations)?),
            )),
            Expr::BinaryOp { left, op: BinaryOperator::Or, right } => Ok(Cond::Or(
                Box::new(self.condition(left, markers, operations)?),
                Box::new(self.condition(right, markers, operations)?),
            )),
            Expr::IsNull(c) | Expr::IsNotNull(c) => {
                *operations += 1;
                Ok(Cond::IsNull(self.column(c)?, matches!(e, Expr::IsNull(_))))
            }
            Expr::BinaryOp { left, op, right } => {
                *operations += 1;
                let op = match op {
                    BinaryOperator::Eq => Op::Eq,
                    BinaryOperator::NotEq => Op::Ne,
                    BinaryOperator::Lt => Op::Lt,
                    BinaryOperator::LtEq => Op::Le,
                    BinaryOperator::Gt => Op::Gt,
                    BinaryOperator::GtEq => Op::Ge,
                    _ => return Err(Bad::Syntax),
                };
                let column = self.column(left)?;
                let kind = self.kind(column);
                let ordered = !matches!(op, Op::Eq | Op::Ne);
                if kind == Kind::Stream {
                    return Err(Bad::Type);
                }
                let operand = match right.as_ref() {
                    Expr::Identifier(_) | Expr::CompoundIdentifier(_) => {
                        // `{column} = {column}` is the only form between
                        // columns.
                        let other = self.column(right)?;
                        if op != Op::Eq {
                            return Err(Bad::Syntax);
                        }
                        if self.kind(other) != kind {
                            return Err(Bad::Type);
                        }
                        Operand::Column(other)
                    }
                    Expr::Value(v) => match &v.value {
                        SqlValue::Placeholder(p) if p == "?" => {
                            if kind == Kind::Str && ordered {
                                return Err(Bad::Type);
                            }
                            *markers += 1;
                            Operand::Marker(*markers - 1)
                        }
                        SqlValue::SingleQuotedString(s) => {
                            if kind != Kind::Str || ordered {
                                return Err(Bad::Type);
                            }
                            Operand::Str(s.clone())
                        }
                        SqlValue::Number(n, false) => {
                            if kind != Kind::Int {
                                return Err(Bad::Type);
                            }
                            Operand::Int(n.parse().map_err(|_| Bad::Syntax)?)
                        }
                        _ => return Err(Bad::Syntax),
                    },
                    Expr::UnaryOp { op: UnaryOperator::Minus, expr } => match expr.as_ref() {
                        Expr::Value(v) => match &v.value {
                            SqlValue::Number(n, false) => {
                                if kind != Kind::Int {
                                    return Err(Bad::Type);
                                }
                                let n: i64 = n.parse().map_err(|_| Bad::Syntax)?;
                                Operand::Int(i32::try_from(-n).map_err(|_| Bad::Syntax)?)
                            }
                            _ => return Err(Bad::Syntax),
                        },
                        _ => return Err(Bad::Syntax),
                    },
                    _ => return Err(Bad::Syntax),
                };
                Ok(Cond::Compare(column, op, operand))
            }
            _ => Err(Bad::Syntax),
        }
    }
}

impl Cond {
    /// The highest table index it reads.
    fn last_table(&self) -> usize {
        match self {
            Cond::And(a, b) | Cond::Or(a, b) => a.last_table().max(b.last_table()),
            Cond::IsNull(r, _) => r.table,
            Cond::Compare(r, _, Operand::Column(o)) => r.table.max(o.table),
            Cond::Compare(r, _, _) => r.table,
        }
    }

    /// The operations that must all hold, AND split apart.
    fn conjuncts<'a>(&'a self, out: &mut Vec<&'a Cond>) {
        match self {
            Cond::And(a, b) => {
                a.conjuncts(out);
                b.conjuncts(out);
            }
            c => out.push(c),
        }
    }

    fn holds(&self, rows: &[&[Value]], params: &[Value]) -> bool {
        match self {
            Cond::And(a, b) => a.holds(rows, params) && b.holds(rows, params),
            Cond::Or(a, b) => a.holds(rows, params) || b.holds(rows, params),
            Cond::IsNull(r, null) => matches!(rows[r.table][r.column], Value::Null) == *null,
            Cond::Compare(r, op, operand) => {
                let left = &rows[r.table][r.column];
                let right = match operand {
                    Operand::Column(o) => &rows[o.table][o.column],
                    Operand::Marker(m) => &params[*m],
                    Operand::Int(i) => return compare(left, *op, &Value::Int(*i)),
                    Operand::Str(s) => return matches!(left, Value::Str(l) if (l == s) == (*op == Op::Eq)),
                };
                compare(left, *op, right)
            }
        }
    }
}

/// `left op right`. A null on either side, or values of different types,
/// make every comparison false, `<>` included (inferred: Microsoft limits
/// null tests to IS NULL and IS NOT NULL).
fn compare(left: &Value, op: Op, right: &Value) -> bool {
    match (left, right) {
        (Value::Int(l), Value::Int(r)) => match op {
            Op::Eq => l == r,
            Op::Ne => l != r,
            Op::Lt => l < r,
            Op::Le => l <= r,
            Op::Gt => l > r,
            Op::Ge => l >= r,
        },
        (Value::Str(l), Value::Str(r)) => match op {
            Op::Eq => l == r,
            Op::Ne => l != r,
            _ => false,
        },
        _ => false,
    }
}

/// A view's rows: for each, the row index in each of the plan's tables.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rows {
    pub width: usize,
    pub indices: Vec<u32>,
}

impl Rows {
    pub fn len(&self) -> usize {
        self.indices.len() / self.width
    }

    pub fn is_empty(&self) -> bool {
        self.indices.is_empty()
    }

    /// Row `i`'s index in each table.
    pub fn get(&self, i: usize) -> &[u32] {
        &self.indices[i * self.width..(i + 1) * self.width]
    }
}

/// More than [`MAX_RESULT_ROWS`] rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TooLarge;

impl Plan {
    /// The rows of `tables` (each the rows of [`Plan::tables`]' table, in
    /// that order) that the query selects, with `params` for its markers
    /// (exactly [`Plan::markers`] of them).
    ///
    /// The join is nested loops in the table list's order. Each table's
    /// candidates come from an index when an AND-ed `=` ties one of its
    /// columns to an earlier table or to a value; each AND-ed operation is
    /// checked as soon as its last table has a row.
    pub fn execute(&self, tables: &[&[Vec<Value>]], params: &[Value]) -> Result<Rows, TooLarge> {
        assert_eq!(tables.len(), self.tables.len());
        assert_eq!(params.len(), self.markers);
        if tables.is_empty() {
            return Ok(Rows { width: 1, indices: Vec::new() });
        }
        let mut conjuncts = Vec::new();
        if let Some(f) = &self.filter {
            f.conjuncts(&mut conjuncts);
        }
        let mut levels: Vec<Level<'_>> = (0..tables.len()).map(|_| Level::default()).collect();
        for c in conjuncts {
            let at = c.last_table();
            if levels[at].key.is_none()
                && let Cond::Compare(r, Op::Eq, operand) = c
            {
                let key = match operand {
                    Operand::Column(o) if r.table == at && o.table < at => Some((r.column, Key::Column(*o))),
                    Operand::Column(o) if o.table == at && r.table < at => Some((o.column, Key::Column(*r))),
                    Operand::Int(_) | Operand::Str(_) | Operand::Marker(_) => Some((r.column, Key::Operand(operand))),
                    _ => None,
                };
                if let Some((column, key)) = key {
                    let mut index: HashMap<&Value, Vec<u32>> = HashMap::new();
                    for (i, row) in tables[at].iter().enumerate() {
                        if !matches!(row[column], Value::Null) {
                            index.entry(&row[column]).or_default().push(i as u32);
                        }
                    }
                    levels[at].key = Some((key, index));
                    levels[at].checks.push(c);
                    continue;
                }
            }
            levels[at].checks.push(c);
        }
        let mut out = Rows { width: tables.len(), indices: Vec::new() };
        let mut chosen = vec![0u32; tables.len()];
        let mut rows: Vec<&[Value]> = vec![&[]; tables.len()];
        let ctx = Join { tables, params, levels: &levels };
        ctx.walk(0, &mut chosen, &mut rows, &mut out)?;
        self.finish(tables, out)
    }

    /// ORDER BY, then DISTINCT.
    fn finish(&self, tables: &[&[Vec<Value>]], mut rows: Rows) -> Result<Rows, TooLarge> {
        let value = |rows: &Rows, i: usize, r: Ref| -> Value {
            tables[r.table][rows.get(i)[r.table] as usize][r.column].clone()
        };
        if !self.order.is_empty() {
            // Strings group, in the order of their first row (inferred:
            // Microsoft leaves the groups' order undefined); integers
            // ascend, null first (inferred).
            let mut keys: Vec<Vec<(u8, i64)>> = Vec::with_capacity(rows.len());
            let mut ranks: Vec<HashMap<String, i64>> = vec![HashMap::new(); self.order.len()];
            for i in 0..rows.len() {
                let mut key = Vec::with_capacity(self.order.len());
                for (k, &r) in self.order.iter().enumerate() {
                    key.push(match value(&rows, i, r) {
                        Value::Null => (0, 0),
                        Value::Int(n) => (1, i64::from(n)),
                        Value::Str(s) => {
                            let next = ranks[k].len() as i64;
                            (1, *ranks[k].entry(s).or_insert(next))
                        }
                        Value::Binary => (1, 0),
                    });
                }
                keys.push(key);
            }
            let mut order: Vec<usize> = (0..rows.len()).collect();
            order.sort_by(|&a, &b| keys[a].cmp(&keys[b]));
            let mut sorted = Vec::with_capacity(rows.indices.len());
            for i in order {
                sorted.extend_from_slice(rows.get(i));
            }
            rows.indices = sorted;
        }
        if self.distinct {
            let mut seen = std::collections::HashSet::new();
            let mut kept = Vec::new();
            for i in 0..rows.len() {
                let values: Vec<Value> = self.output.iter().map(|&r| value(&rows, i, r)).collect();
                if seen.insert(values) {
                    kept.extend_from_slice(rows.get(i));
                }
            }
            rows.indices = kept;
        }
        Ok(rows)
    }

    /// The type of output column `i`'s values.
    pub fn kind(&self, r: Ref) -> Kind {
        self.kinds[r.table][r.column]
    }
}

enum Key<'a> {
    Column(Ref),
    Operand(&'a Operand),
}

#[derive(Default)]
struct Level<'a> {
    /// The indexed column's lookup and the index.
    key: Option<(Key<'a>, HashMap<&'a Value, Vec<u32>>)>,
    /// The operations whose last table is this one.
    checks: Vec<&'a Cond>,
}

struct Join<'a, 'b> {
    tables: &'b [&'a [Vec<Value>]],
    params: &'b [Value],
    levels: &'b [Level<'a>],
}

impl<'a> Join<'a, '_> {
    fn walk(&self, at: usize, chosen: &mut [u32], rows: &mut [&'a [Value]], out: &mut Rows) -> Result<(), TooLarge> {
        if at == self.tables.len() {
            if out.len() == MAX_RESULT_ROWS {
                return Err(TooLarge);
            }
            out.indices.extend_from_slice(chosen);
            return Ok(());
        }
        let level = &self.levels[at];
        let all: Vec<u32>;
        let candidates: &[u32] = match &level.key {
            None => {
                all = (0..self.tables[at].len() as u32).collect();
                &all
            }
            Some((key, index)) => {
                let want: Value = match key {
                    Key::Column(r) => rows[r.table][r.column].clone(),
                    Key::Operand(Operand::Int(i)) => Value::Int(*i),
                    Key::Operand(Operand::Str(s)) => Value::Str(s.clone()),
                    Key::Operand(Operand::Marker(m)) => self.params[*m].clone(),
                    Key::Operand(Operand::Column(_)) => unreachable!("a column key is Key::Column"),
                };
                index.get(&want).map_or(&[], Vec::as_slice)
            }
        };
        for &i in candidates {
            chosen[at] = i;
            rows[at] = &self.tables[at][i as usize];
            if level.checks.iter().all(|c| c.holds(rows, self.params)) {
                self.walk(at + 1, chosen, rows, out)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
