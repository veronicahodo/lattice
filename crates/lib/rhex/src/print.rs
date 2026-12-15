use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};

use crate::{Rhex, data::RhexData};

pub fn compact_b64(s: &str) -> String {
    if s.len() > 13 {
        format!("{}...{}", &s[..5], &s[s.len() - 5..])
    } else {
        s.to_string()
    }
}

impl Rhex {
    pub fn pretty_print(&self) -> String {
        self.pretty_print_with(false)
    }

    pub fn pretty_print_full(&self) -> String {
        self.pretty_print_with(true)
    }

    pub fn pretty_print_with(&self, full: bool) -> String {
        let fmt_b64 = |bytes: &[u8]| -> String {
            let encoded = URL_SAFE_NO_PAD.encode(bytes);
            if full { encoded } else { compact_b64(&encoded) }
        };

        let magic = match self.magic.as_slice() {
            b"RHEX\x00\x01" => "V1",
            b"RHEX\x00\x02" => "V2",
            b"RHEX\x00\x03" => "V3",
            _ => "Unknown",
        };
        let prev_hash = match self.intent.prev {
            Some(prev) => fmt_b64(&prev),
            None => "None".to_string(),
        };
        let scope = match self.intent.scope.as_str() {
            "" => "(root)".to_string(),
            _ => self.intent.scope.clone(),
        };
        let author = crate::signature::format_sigil(&self.intent.author);
        let usher = fmt_b64(self.intent.usher.as_bytes());
        let schema = match &self.intent.schema {
            Some(schema) => schema.as_str(),
            None => "None",
        };

        let sigs: Vec<String> = self
            .sigs
            .iter()
            .map(|sig| {
                let s = sig.print();
                if full || s.len() <= 80 {
                    s
                } else {
                    format!("{}...{}", &s[..40], &s[s.len() - 20..])
                }
            })
            .collect();
        let sigs = format!("\n\t\t{}", sigs.join("\n\t\t"));
        let curr = match self.curr {
            Some(curr) => fmt_b64(&curr),
            None => "None".to_string(),
        };
        let data_hash = match self.intent.data_hash {
            Some(hash) => fmt_b64(&hash),
            None => "None".to_string(),
        };
        let data: RhexData = if !self.data.is_empty() {
            cbor2::from_slice(&self.data).unwrap_or(RhexData::None)
        } else {
            RhexData::None
        };
        let data_str = {
            let raw = data.print();
            if full || raw.len() <= 160 {
                raw
            } else {
                format!("{}...{} ({} chars)", &raw[..80], &raw[raw.len() - 20..], raw.len())
            }
        };
        let context_str = match &self.context {
            Some(context) => {
                let time = time::print_gt(&context.at);
                let spacial = match &context.s {
                    Some(spacial) => format!(
                        "\ts_ref: {}\n\t\t\ts_data: {:?}",
                        spacial.s_ref, spacial.s_data
                    ),
                    None => "None".to_string(),
                };
                format!("{{\n\t\t\tat: {}\n\t\t\ts: {}\n\t\t}}", time, spacial)
            }
            None => "None".to_string(),
        };

        format!(
            "Rhex: {{\n\tmagic: {},\n\tintent: {{\n\t\tprev: {},\n\t\tscope: {},\n\t\tauthor: {},\n\t\tusher: {},\n\t\trt: {},\n\t\tschema: {},\n\t\tdata_hash: {},\n\t}},\n\tdata: {},\n\tcontext: {},\n\tsigs: {},\n\tcurr: {},\n}}",
            magic,
            prev_hash,
            scope,
            author,
            usher,
            self.intent.rt,
            schema,
            data_hash,
            data_str,
            context_str,
            sigs,
            curr
        )
    }
}
