//! Cases made by hand: a case is a person, site, or other whole that sources belong to. Importing a
//! spreadsheet makes cases too; these operations are for adding one in the interface, and putting
//! sources into it or taking them out. Each change is logged and can be undone.

use rusqlite::{params, OptionalExtension, Transaction};
use serde_json::json;

use crate::event;
use crate::project::Project;
use crate::query::CaseRow;
use crate::{Error, Result};

fn require_case(tx: &Transaction, case_id: i64) -> Result<()> {
    let found: Option<i64> = tx.query_row("SELECT id FROM research_case WHERE id = ?1", [case_id], |r| r.get(0)).optional()?;
    found.map(|_| ()).ok_or(Error::NotFound { what: "case", id: case_id })
}

fn require_source(tx: &Transaction, source_id: i64) -> Result<()> {
    let found: Option<i64> = tx.query_row("SELECT id FROM source WHERE id = ?1", [source_id], |r| r.get(0)).optional()?;
    found.map(|_| ()).ok_or(Error::NotFound { what: "source", id: source_id })
}

fn is_member(tx: &Transaction, case_id: i64, source_id: i64) -> Result<bool> {
    let found: Option<i64> = tx
        .query_row("SELECT 1 FROM case_member WHERE case_id = ?1 AND source_id = ?2 LIMIT 1", params![case_id, source_id], |r| r.get(0))
        .optional()?;
    Ok(found.is_some())
}

impl Project {
    /// Adds a case. The name must not be empty and must not match another case's name, ignoring capitals.
    pub fn add_case(&mut self, name: &str, notes: &str) -> Result<CaseRow> {
        self.ensure_writable()?;
        let name = name.trim();
        if name.is_empty() {
            return Err(Error::Invalid("a case needs a name".to_string()));
        }
        let tx = self.conn.transaction()?;
        // Compared in Rust rather than SQL, because SQLite only folds the capitals of plain English letters.
        let wanted = name.to_lowercase();
        let existing: Vec<String> = {
            let mut stmt = tx.prepare("SELECT name FROM research_case")?;
            let rows = stmt.query_map([], |r| r.get(0))?;
            rows.collect::<std::result::Result<_, _>>()?
        };
        if let Some(clash) = existing.iter().find(|n| n.trim().to_lowercase() == wanted) {
            return Err(Error::Invalid(format!("there is already a case named '{clash}'")));
        }
        // A case's number is never given to another case afterwards, even when Undo removes the case (project format 16).
        let id = crate::ids::next_id(&tx, crate::ids::Kind::Case)?;
        tx.execute("INSERT INTO research_case (id, name, notes) VALUES (?1, ?2, ?3)", params![id, name, notes])?;
        event::insert(&tx, &self.actor, &self.session, "case.add", Some(("case", id)), None, Some(&json!({ "name": name, "notes": notes })))?;
        tx.commit()?;
        self.get_case(id)
    }

    /// Gives a case another name. The rules are those for a new case; the same name with other capitals is allowed.
    pub fn rename_case(&mut self, case_id: i64, name: &str) -> Result<CaseRow> {
        self.ensure_writable()?;
        let name = name.trim();
        if name.is_empty() {
            return Err(Error::Invalid("a case needs a name".to_string()));
        }
        let tx = self.conn.transaction()?;
        require_case(&tx, case_id)?;
        let before: String = tx.query_row("SELECT name FROM research_case WHERE id = ?1", [case_id], |r| r.get(0))?;
        if before == name {
            drop(tx);
            return self.get_case(case_id);
        }
        let wanted = name.to_lowercase();
        let others: Vec<String> = {
            let mut stmt = tx.prepare("SELECT name FROM research_case WHERE id <> ?1")?;
            let rows = stmt.query_map([case_id], |r| r.get(0))?;
            rows.collect::<std::result::Result<_, _>>()?
        };
        if let Some(clash) = others.iter().find(|n| n.trim().to_lowercase() == wanted) {
            return Err(Error::Invalid(format!("there is already a case named '{clash}'")));
        }
        tx.execute("UPDATE research_case SET name = ?1 WHERE id = ?2", params![name, case_id])?;
        event::insert(&tx, &self.actor, &self.session, "case.rename", Some(("case", case_id)), Some(&json!({ "name": before })), Some(&json!({ "name": name })))?;
        tx.commit()?;
        self.get_case(case_id)
    }

    /// Deletes a case: its place in the list, what belongs to it, and its values for the variables of cases. The documents themselves,
    /// and their codings, stay. Undo puts all of it back. A case that a memo is about is kept, so that no memo loses what it is about.
    pub fn delete_case(&mut self, case_id: i64) -> Result<()> {
        self.ensure_writable()?;
        let tx = self.conn.transaction()?;
        require_case(&tx, case_id)?;
        let memos: i64 = tx.query_row("SELECT COUNT(*) FROM memo WHERE scope = 'case' AND target_id = ?1", [case_id], |r| r.get(0))?;
        if memos > 0 {
            return Err(Error::Invalid("a memo is about this case; delete the memo first".to_string()));
        }
        let (name, notes): (String, String) = tx.query_row("SELECT name, notes FROM research_case WHERE id = ?1", [case_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
        let members: Vec<(Option<i64>, Option<i64>)> = {
            let mut stmt = tx.prepare("SELECT source_id, unit_id FROM case_member WHERE case_id = ?1 ORDER BY rowid")?;
            let rows = stmt.query_map([case_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
            rows.collect::<std::result::Result<_, _>>()?
        };
        let values: Vec<(i64, Option<String>)> = {
            let mut stmt = tx.prepare(
                "SELECT av.attribute_id, av.value FROM attribute_value av JOIN attribute a ON a.id = av.attribute_id
                 WHERE a.applies_to = 'case' AND av.target_id = ?1 ORDER BY av.attribute_id",
            )?;
            let rows = stmt.query_map([case_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
            rows.collect::<std::result::Result<_, _>>()?
        };
        tx.execute("DELETE FROM case_member WHERE case_id = ?1", [case_id])?;
        tx.execute(
            "DELETE FROM attribute_value WHERE target_id = ?1 AND attribute_id IN (SELECT id FROM attribute WHERE applies_to = 'case')",
            [case_id],
        )?;
        tx.execute("DELETE FROM research_case WHERE id = ?1", [case_id])?;
        event::insert(
            &tx,
            &self.actor,
            &self.session,
            "case.delete",
            Some(("case", case_id)),
            Some(&json!({ "name": name, "notes": notes, "members": members, "values": values })),
            None,
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Makes a source a member of a case. A source already in the case stays as it is, and nothing is logged.
    pub fn assign_source_to_case(&mut self, case_id: i64, source_id: i64) -> Result<()> {
        self.ensure_writable()?;
        let tx = self.conn.transaction()?;
        require_case(&tx, case_id)?;
        require_source(&tx, source_id)?;
        if is_member(&tx, case_id, source_id)? {
            return Ok(());
        }
        tx.execute("INSERT INTO case_member (case_id, source_id) VALUES (?1, ?2)", params![case_id, source_id])?;
        event::insert(
            &tx,
            &self.actor,
            &self.session,
            "case.assign",
            Some(("case", case_id)),
            Some(&json!({ "source_id": source_id, "member": false })),
            Some(&json!({ "source_id": source_id, "member": true })),
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Takes a source out of a case. A source that is not in it is left alone, and nothing is logged.
    /// Units of the source that belong to the case are not touched.
    pub fn unassign_source_from_case(&mut self, case_id: i64, source_id: i64) -> Result<()> {
        self.ensure_writable()?;
        let tx = self.conn.transaction()?;
        require_case(&tx, case_id)?;
        require_source(&tx, source_id)?;
        if !is_member(&tx, case_id, source_id)? {
            return Ok(());
        }
        tx.execute("DELETE FROM case_member WHERE case_id = ?1 AND source_id = ?2", params![case_id, source_id])?;
        event::insert(
            &tx,
            &self.actor,
            &self.session,
            "case.unassign",
            Some(("case", case_id)),
            Some(&json!({ "source_id": source_id, "member": true })),
            Some(&json!({ "source_id": source_id, "member": false })),
        )?;
        tx.commit()?;
        Ok(())
    }
}
