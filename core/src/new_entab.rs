use std::sync::OnceLock;

use anyhow::Result;
use reqwest::header;
use reqwest::Client;
use serde::Deserialize;
use serde::Serialize;

use crate::login::StrToken;
use crate::Assignment;

pub static TOKEN: OnceLock<StrToken> = OnceLock::new();
pub static CLIENT: OnceLock<Client> = OnceLock::new();

pub struct State {
    client: Client,
    token: StrToken,
}

#[derive(Serialize)]
#[allow(non_snake_case)]
struct DashboardAssignmentReq {
    value: String,
    flag: String,
    #[serde(rename = "Device")]
    device: bool,
    #[serde(rename = "Key")]
    key: String,
}

#[derive(Deserialize)]
struct AssignmentResponse {
    #[serde(rename = "assignmentList")]
    assignment_list: Option<String>, // stringified JSON array, or null
    result: String,
    error: String,
}

#[derive(Deserialize)]
struct ClassDetailsResponse {
    #[serde(rename = "classDetails")]
    class_details: Option<String>, // stringified JSON array
    result: String,
    error: String,
}

#[derive(Deserialize)]
struct RawAssignment {
    #[serde(rename = "SerialNo")]
    serial_no: i64,
    #[serde(rename = "AssignmentID")]
    assignment_id: i64,
    #[serde(rename = "ATitle")]
    title: String,
    #[serde(rename = "ADate")]
    date: String,
    #[serde(rename = "TypeName")]
    type_name: String, // "Home Work" / "Activity"
    #[serde(rename = "SubjectName")]
    subject: String,
    #[serde(rename = "EmployeeName")]
    employee: String,
    #[serde(rename = "AttachmentCount")]
    attachment_count: i64,
    #[serde(rename = "AttachFiles")]
    attach_files: String, // "" when none
    #[serde(rename = "ADescription")]
    description: String,
}

impl State {
    pub fn new(client: Client, token: StrToken) -> Self {
        Self { client, token }
    }
}

#[derive(Serialize)]
#[allow(non_snake_case)]
struct AssignmentReq<'a> {
    flag: &'a str,
    #[serde(rename = "UniqueID")]
    unique_id: i64,
    #[serde(rename = "examSubjectID")]
    exam_subject_id: i64,
    fromDate: &'a str,
    toDate: &'a str,
    #[serde(rename = "Device")]
    device: bool,
    #[serde(rename = "Key")]
    key: &'a str,
}

impl State {
    pub async fn get_circular(&self) -> Result<Vec<Assignment>> {
        let body = AssignmentReq {
            flag: "GetStudentAssignmentList",
            unique_id: 0,
            exam_subject_id: 0,
            fromDate: "",
            toDate: "",
            device: false,
            key: &self.token.key,
        };

        let text = self
            .client
            .post("https://prodapi.entab.org/api/StudentPortal/StudentAssignment")
            .bearer_auth(&self.token.token) // the JWT
            .header("SchoolCode", "LVISGH")
            .header(header::ORIGIN, "https://entab.online")
            .header(header::REFERER, "https://entab.online/")
            .header("Sec-Fetch-Dest", "empty")
            .header("Sec-Fetch-Mode", "cors")
            .header("Sec-Fetch-Site", "cross-site")
            .json(&body) // sets Content-Type: application/json
            .send()
            .await?
            .error_for_status()?
            .text()
            .await?;

        let outer: ClassDetailsResponse = serde_json::from_str(&text)?;
        if outer.result != "OK" {
            anyhow::bail!("portal error: {}", outer.error);
        }

        // layer 3: assignmentList is itself a JSON array in a string (may be null)
        let raws: Vec<RawAssignment> = match outer.class_details {
            Some(s) => serde_json::from_str(&s)?,
            None => Vec::new(),
        };

        Ok(raws
            .into_iter()
            .map(|r| Assignment {
                id: r.assignment_id.to_string(),
                name: r.title,
                date: r.date,
                type_: r.subject, // or r.type_name — see below
                s_no: r.serial_no.to_string(),
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        login::{self, Login, LoginOutput},
        new_entab::{State, CLIENT, TOKEN},
    };
    use anyhow::Result;

    #[tokio::test]
    async fn test_get_circular() -> Result<()> {
        let _ = login::VERSION.set(login::Version::New);
        let LoginOutput::New(client, token) = Login::login(false, true).await? else {
            unreachable!()
        };

        let _ = TOKEN.set(token.clone());

        let _ = CLIENT.set(client.clone());

        let state = State::new(client, token);
        let circulars = state.get_circular().await?;
        println!("{:?}", circulars.len());
        println!("{:?}", circulars[0]);
        println!("{:?}", circulars[0].get_attachments().await?);

        Ok(())
    }
}
