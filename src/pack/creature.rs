// Minimal RBF0 writer for CCreatureMetaData. Descriptor IDs are assigned in
// encounter order. Each array carries a content attribute and raw byte child.
use super::Slots;

struct Rbf {
    bytes: Vec<u8>,
    names: Vec<String>,
}
impl Rbf {
    fn field(&mut self, name: &str, kind: u8) {
        let id = self
            .names
            .iter()
            .position(|n| n == name)
            .unwrap_or(self.names.len());
        self.bytes.extend([id as u8, kind]);
        if id == self.names.len() {
            self.names.push(name.into());
            self.bytes.extend((name.len() as u16).to_le_bytes());
            self.bytes.extend(name.as_bytes());
        }
    }
    fn begin(&mut self, name: &str, attributes: u8) {
        self.field(name, 0);
        self.bytes.extend([0, 0, 0, 0, attributes, 0]);
    }
    fn end(&mut self) {
        self.bytes.extend([255, 255]);
    }
    fn expression(&mut self, prop: bool, index: u32, expression: u32) {
        let prefix = if prop { "pedProp" } else { "pedComp" };
        self.begin("Item", 0);
        for (field, value) in [
            ("ID", if prop { 0 } else { 6 }),
            ("VarIndex", index),
            ("ExpressionIndex", expression),
        ] {
            self.field(&format!("{prefix}{field}"), 0x10);
            self.bytes.extend(value.to_le_bytes());
        }
        let id = if prop { 13201u16 } else { 28462u16 }.to_le_bytes();
        for (field, data) in [
            ("tracks", &[33u8][..]),
            ("ids", &id[..]),
            ("types", &[2]),
            ("components", &[1]),
        ] {
            self.begin(field, 1);
            self.field("content", 0x60);
            let content = if field == "ids" {
                "short_array"
            } else {
                "char_array"
            };
            self.bytes.extend((content.len() as u16).to_le_bytes());
            self.bytes.extend(content.as_bytes());
            self.bytes.extend([253, 255]);
            self.bytes.extend((data.len() as u32).to_le_bytes());
            self.bytes.extend(data);
            self.end();
        }
        self.end();
    }
}

pub(super) fn encode(slots: &Slots<'_>) -> Option<Vec<u8>> {
    let mut file = Rbf {
        bytes: b"RBF0".to_vec(),
        names: vec![],
    };
    file.begin("CCreatureMetaData", 0);
    let mut any = false;
    for (prop, slot, container) in [
        (false, "feet", "pedCompExpressions"),
        (true, "p_head", "pedPropExpressions"),
    ] {
        file.begin(container, 0);
        let mut initialized = false;
        for (index, item) in slots.get(slot).into_iter().flatten().enumerate() {
            if item
                .omitted_metadata
                .contains(&crate::project::MetadataRule::Creature)
                || (if prop {
                    item.hair_scale()
                } else {
                    item.heel_height()
                })
                .is_none()
            {
                continue;
            }
            if prop && !initialized {
                // Baseline expression for a ped with no hat equipped.
                file.expression(true, u32::MAX, u32::MAX);
            }
            initialized = true;
            any = true;
            file.expression(prop, index as u32, if prop { 0 } else { 4 });
        }
        file.end();
    }
    file.end();
    any.then_some(file.bytes)
}
