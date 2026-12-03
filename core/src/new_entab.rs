use std::sync::OnceLock;

use anyhow::Context;
use anyhow::Result;
use reqwest::header;
use reqwest::Client;
use serde::Deserialize;
use serde::Serialize;

use crate::login::StrToken;
use crate::Assignment;

pub static TOKEN: OnceLock<StrToken> = OnceLock::new();
pub static CLIENT: OnceLock<Client> = OnceLock::new();

#[derive(Default)]
pub struct State {
    client: Client,
    token: StrToken,
}
#[derive(Deserialize)]
struct RawCircular {
    #[serde(rename = "ContentID")]
    id: i64,
    #[serde(rename = "Title")]
    title: String,
    #[serde(rename = "CDate")]
    date: String, // "2026-12-02T13:29:27"
    #[serde(rename = "CNType")]
    cn_type: String, // "Circular"
}

#[derive(Deserialize)]
pub struct CircularResponse {
    #[serde(rename = "classDetails")]
    pub(crate) class_details: Option<String>, // stringified JSON array
    pub(crate) result: String,
    pub(crate) error: String,
}

#[derive(Deserialize)]
pub(crate) struct CircularDtlResponse {
    #[serde(rename = "classDetails", default)]
    pub(crate) class_details: Option<String>, // stringified 1-element array
}

#[derive(Deserialize)]
pub(crate) struct RawCircularDtl {
    #[serde(rename = "Description")]
    pub(crate) description: String,
    // Title, CDate, CNType, AttachFiles also present if you want them
}

#[derive(Serialize)]
#[allow(non_snake_case)]
pub struct CircularReq<'a> {
    pub(crate) flag: &'a str,
    pub(crate) contentID: i64,
    pub(crate) cnType: &'a str,
    pub(crate) seType: &'a str,
    pub(crate) inputJson: CircularInput<'a>,
    pub(crate) Device: bool,
    pub(crate) Key: &'a str,
}

#[derive(Serialize)]
#[allow(non_snake_case)]
pub struct CircularInput<'a> {
    pub title: &'a str,
    pub description: &'a str,
    pub cDate: &'a str,
    pub dueDate: &'a str,
    pub isCategorey: i64, // note the API's spelling
    pub detailValueID: &'a str,
}

impl State {
    pub async fn get_circular(&self) -> Result<Vec<Assignment>> {
        let tok = &self.token;

        let body = CircularReq {
            flag: "GetCircularListStudent",
            contentID: 0,
            cnType: "",
            seType: "",
            inputJson: CircularInput {
                title: "",
                description: "",
                cDate: "",
                dueDate: "",
                isCategorey: -1,
                detailValueID: "",
            },
            Device: false,
            Key: &tok.key,
        };

        let resp: CircularResponse = self
            .client
            .post("https://prodapi.entab.org/api/ParentPortal/GetPostCircular")
            .bearer_auth(&tok.token)
            .header("SchoolCode", "LVISGH")
            .header(header::ORIGIN, "https://entab.online")
            .header(header::REFERER, "https://entab.online/")
            .header("Sec-Fetch-Dest", "empty")
            .header("Sec-Fetch-Mode", "cors")
            .header("Sec-Fetch-Site", "cross-site")
            .json(&body)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;

        let raws: Vec<RawCircular> = match resp.class_details {
            Some(s) => serde_json::from_str(&s).context("parsing circular list")?,
            None => Vec::new(),
        };

        Ok(raws
            .into_iter()
            .enumerate()
            .map(|(i, c)| Assignment {
                id: c.id.to_string(),
                name: c.title,
                date: c.date,
                type_: c.cn_type,
                s_no: (i + 1).to_string(),
            })
            .collect())
    }
    pub async fn attachment_url(&self, file_name: &str, kind: &str) -> Result<String> {
        let tok = TOKEN.get().context("TOKEN not initialized")?;

        let resp: AttachUrlResp = self
            .client
            .post("https://prodapi.entab.org/api/LessonPlan/GetLessonPlanAttachmentBase64")
            .bearer_auth(&tok.token)
            .header("SchoolCode", "LVISGH")
            .header(header::ORIGIN, "https://entab.online")
            .header(header::REFERER, "https://entab.online/")
            .header("Sec-Fetch-Dest", "empty")
            .header("Sec-Fetch-Mode", "cors")
            .header("Sec-Fetch-Site", "cross-site")
            .json(&AttachUrlReq {
                value: file_name,
                r#type: kind,
                Device: false,
                Key: &tok.key,
            })
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;

        if resp.result != "OK" {
            anyhow::bail!("attachment url failed for {file_name}: {}", resp.error);
        }
        Ok(resp.url)
    }
}

#[derive(Serialize)]
#[allow(non_snake_case)]
struct AttachUrlReq<'a> {
    value: &'a str,  // file name, e.g. "367110-1.pdf"
    r#type: &'a str, // "Assignment" | "Circular" | ...
    Device: bool,
    Key: &'a str,
}

#[derive(Deserialize)]
struct AttachUrlResp {
    #[serde(rename = "classDetails")]
    url: String, // the presigned S3 URL
    result: String,
    error: String,
}

pub mod homework {
    use super::*;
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
        pub async fn get_hw(&self) -> Result<Vec<Assignment>> {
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
        let circulars = state.get_hw().await?;
        println!("{:?}", circulars.len());
        println!("{:?}", circulars[0]);
        println!("{:?}", circulars[0].get_attachments().await?);

        Ok(())
    }
}
