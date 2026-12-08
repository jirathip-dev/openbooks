use std::sync::Arc;

use openbooks_core::{OrgId, Word};
use openbooks_db::{members, org};
use sqlx::PgConnection;

use crate::kernel::{Packs, pack_of};
use crate::tools::{answer, listing};
use crate::{Area, Ask, Error, Host, Kind, Openbooks, Operation, Serve, Work};

pub(super) const AREA: Area = Area::of(&[TOOLS, CALL_TOOL]);

const TOOLS: Operation = crate::closed_read!("tools", Word::Read, "Lists the tools offered to the caller, as an MCP tool list in JSON; each is called at tool.call.", {} -> String);

const CALL_TOOL: Operation = crate::call!("tool.call", Word::Read, "Calls an offered tool by name, answered in the agent view; the tool's own word is checked too.", {
    tool: String = "The tool's name, as the tool list gives it.",
    arguments: Option<String> = "The tool's arguments as one JSON object of text values, by the names its input schema gives; absent for none.",
} -> String);

impl<H: Host + 'static> Openbooks<H> {
    /// The tools offered to the person signed in, as the MCP tool list the local and remote servers serve.
    pub async fn tools(&self, org: OrgId) -> Result<String, Error> {
        Ok(listing(&self.offered(org, TOOLS).await?))
    }

    /// Calls an offered tool with its arguments by name through its mount's serve, answered in the agent view: 50 rows, a size cap, free text scrubbed.
    pub async fn call_tool(&self, org: OrgId, tool: &str, arguments: &[(&str, &str)]) -> Result<String, Error> {
        let offered = self.offered(org, CALL_TOOL).await?;
        let op = offered.into_iter().find(|op| op.name() == tool);
        let found = op.and_then(|op| Some((op, self.tools.serve(&op)?)));
        let (op, serve) = found.ok_or_else(|| Error::NoSuchTool(tool.to_owned()))?;
        let arguments: Vec<(String, String)> = arguments
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        let detail = arguments
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join(" ");
        let work = served(serve, Arc::clone(&self.packs), org, op, arguments);
        match op.kind() {
            Kind::Write => self.write(org, op, org::record(), detail, None, work).await,
            Kind::Read | Kind::ClosedRead | Kind::Closed | Kind::Call => self.read(org, op, work).await,
        }
    }

    async fn offered(&self, org: OrgId, route: Operation) -> Result<Vec<Operation>, Error> {
        let (tools, signed) = (Arc::clone(&self.tools), self.call()?.signed);
        self.read(org, route, move |db| {
            Box::pin(async move {
                let member = members::member_by_user(db, org, signed.user).await?;
                Ok(member.map_or_else(Vec::new, |m| tools.offered(m.role, &signed)))
            })
        })
        .await
    }
}

fn served(
    serve: Serve,
    packs: Packs,
    org: OrgId,
    op: Operation,
    arguments: Vec<(String, String)>,
) -> impl for<'c> FnOnce(&'c mut PgConnection) -> Work<'c, String> + Send + 'static {
    move |db| {
        Box::pin(async move {
            let pack = pack_of(&packs, db, org).await?;
            let ask = Ask {
                db,
                org,
                tool: op.name(),
                arguments: &arguments,
                tax: pack.tax(),
            };
            Ok(answer(serve(ask).await?))
        })
    }
}
