//! `soap` domain — fetching a WSDL from a running service, and describing a WSDL for the SOAP generator's
//! form: its operations, its address, whether its schema can be turned into model classes.
//!
//! The fetch is a plain GET over the workspace HTTP client — the same one the dictionary download uses —
//! and nothing the service answers is trusted beyond being text to read: the generator parses it and
//! says what it could not.

use arbor_core::prelude::client;
use bennu_core::prelude::BennuState;
use bennu_generate::soap::{parse_soap, parse_wsdl};
use bennu_generate::wsdl_schema::{parse_model, sample_envelope};
use serde::{Deserialize, Serialize};

/// A WSDL is a few hundred kilobytes at the very most; anything past this is not one.
const MAX_WSDL_BYTES: usize = 8 * 1024 * 1024;

#[derive(Deserialize)]
pub struct FetchWsdlArgs {
    pub url: String,
}

#[derive(Serialize)]
pub struct FetchedWsdl {
    pub text: String,
    /// Where it came from after redirects — what a relative `schemaLocation` would be read against.
    pub url: String,
}

/// GET a WSDL (`…?wsdl`, `…/service.wsdl`) from `url`.
#[arbor_rpc::handler]
async fn bennu_soap_fetch_wsdl(_ctx: &BennuState, args: FetchWsdlArgs) -> Result<FetchedWsdl, String> {
    let url = args.url.trim();
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err("Give the address of the service, starting with http:// or https://".to_string());
    }
    let response = client()
        .get(url)
        .header("Accept", "text/xml, application/wsdl+xml, application/xml, */*")
        .send()
        .await
        .map_err(|e| format!("Could not reach {url} — {e}"))?;
    if !response.status().is_success() {
        return Err(format!("{url} answered {}", response.status()));
    }
    let final_url = response.url().to_string();
    let bytes = response.bytes().await.map_err(|e| format!("Reading the answer from {url} failed — {e}"))?;
    if bytes.len() > MAX_WSDL_BYTES {
        return Err(format!("{url} answered with {} MB, which is not a WSDL", bytes.len() / (1024 * 1024)));
    }
    let text = String::from_utf8_lossy(&bytes).into_owned();
    if !text.contains("definitions") && !text.contains("description") {
        return Err(format!("{url} did not answer with a WSDL — try adding ?wsdl to the address"));
    }
    Ok(FetchedWsdl { text, url: final_url })
}

#[derive(Deserialize)]
pub struct WsdlInfoArgs {
    pub wsdl: String,
}

#[derive(Serialize, Default)]
pub struct WsdlOperationView {
    pub name: String,
    pub action: String,
    /// The operation has a schema element for its request — a request can be written from it.
    pub modelled: bool,
    /// The schema elements its request and its response carry, when the messages are `element`-typed.
    pub input: Option<String>,
    pub output: Option<String>,
}

#[derive(Serialize, Default)]
pub struct WsdlInfo {
    pub target_namespace: String,
    pub address: Option<String>,
    pub service: Option<String>,
    pub port: Option<String>,
    pub operations: Vec<WsdlOperationView>,
    /// Types the schema names and does not define (an import that was not followed).
    pub unresolved: Vec<String>,
}

/// What a WSDL offers, for the form: the operations to pick from, where the service is.
#[arbor_rpc::handler]
fn bennu_soap_wsdl_info(_ctx: &BennuState, args: WsdlInfoArgs) -> Result<WsdlInfo, String> {
    let wsdl = parse_wsdl(&args.wsdl)?;
    let model = parse_model(&args.wsdl)?;
    Ok(WsdlInfo {
        target_namespace: wsdl.target_ns,
        address: wsdl.address,
        service: wsdl.service,
        port: wsdl.port,
        operations: model
            .operations
            .iter()
            .map(|o| WsdlOperationView {
                name: o.name.clone(),
                action: o.action.clone(),
                modelled: o.input.is_some(),
                input: o.input.clone(),
                output: o.output.clone(),
            })
            .collect(),
        unresolved: model.schema.unresolved,
    })
}

#[derive(Deserialize)]
pub struct RequestInfoArgs {
    /// The pasted envelope, used unless `from_wsdl`.
    #[serde(default)]
    pub envelope: String,
    #[serde(default)]
    pub wsdl: String,
    /// Read the request the WSDL describes for `operation` instead of the pasted envelope.
    #[serde(default)]
    pub from_wsdl: bool,
    #[serde(default)]
    pub operation: String,
    #[serde(default)]
    pub soap12: bool,
}

#[derive(Serialize)]
pub struct RequestValue {
    /// The Java variable the value becomes an argument as.
    pub name: String,
    /// The element it is the text of.
    pub element: String,
    pub sample: String,
}

#[derive(Serialize)]
pub struct RequestInfo {
    pub operation: String,
    pub namespace: String,
    /// `1.1` | `1.2`
    pub version: String,
    pub values: Vec<RequestValue>,
}

/// What the request says: the operation, its namespace, the SOAP version and every value in it — the
/// arguments the generated call will take. Read the way the generator reads it, so the list and the code agree.
#[arbor_rpc::handler]
fn bennu_soap_request_info(_ctx: &BennuState, args: RequestInfoArgs) -> Result<RequestInfo, String> {
    let envelope = if args.from_wsdl {
        let wsdl = parse_wsdl(&args.wsdl)?;
        let model = parse_model(&args.wsdl)?;
        let operation = if args.operation.trim().is_empty() {
            model.operations.first().map(|o| o.name.clone()).unwrap_or_default()
        } else {
            args.operation.trim().to_string()
        };
        sample_envelope(&model, &wsdl.target_ns, &operation, args.soap12)?
    } else {
        args.envelope.clone()
    };
    let soap = parse_soap(&envelope, false)?;
    Ok(RequestInfo {
        operation: soap.operation.clone(),
        namespace: soap.operation_ns.clone(),
        version: soap.version.to_string(),
        values: soap
            .params
            .iter()
            .map(|p| RequestValue { name: p.name.clone(), element: p.element.clone(), sample: p.sample.clone() })
            .collect(),
    })
}
