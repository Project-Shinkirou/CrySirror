// SPDX-License-Identifier: MPL-2.0
use super::*;

impl Runtime {
    /// Bind the managed Unity player's field-based JSON reader.
    pub fn install_unity_json_bindings(&mut self) {
        self.bind(
            MethodKey::new(
                "UnityEngine.JsonUtility",
                "FromJsonInternal",
                &["System.String", "System.Object", "System.Type"],
                true,
            ),
            |vm, args| {
                if !matches!(args[1], Value::Null) {
                    return Err(Error::Unsupported("Unity JsonUtility overwrite".into()));
                }
                let mark = vm.transient_roots.len();
                let result = (|| -> VmResult<Option<Value>> {
                    let ty = vm.reflected_type(&args[2])?;
                    let text = vm.string_value(&args[0])?;
                    let mut options = options::read(vm, &Value::Null, false)?;
                    options.unity_fields = true;
                    let document = dom::document(vm, &text, options.parse)?;
                    let element = dom::element(vm, document, 0);
                    vm.transient_roots.push(element.clone());
                    let value = reader::decode(vm, element, ty.clone(), options)?;
                    Ok(Some(vm.box_for_type(value, &ty)?))
                })()
                .map_err(|trap| vm.public_error(trap));
                vm.transient_roots.truncate(mark);
                result
            },
        );
    }
}
