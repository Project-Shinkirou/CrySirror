//! Factory-backed System.Lazy<T> using traced instance fields and guest monitors.
use super::*;

const STATE: u32 = 0xf970_0001;
const MODE: u32 = 0xf970_0002;
const FACTORY: u32 = 0xf970_0003;
const PAYLOAD: u32 = 0xf970_0004;
const LOCK: u32 = 0xf970_0005;

const PENDING: i32 = 0;
const INITIALIZING: i32 = 1;
const READY: i32 = 2;
const FAULTED: i32 = 3;
const NO_LOCK: i32 = 0;
const PUBLICATION_ONLY: i32 = 1;
const EXECUTION_AND_PUBLICATION: i32 = 2;

fn field(ty: &TypeHandle, token: u32) -> FieldHandle {
    FieldHandle::new(usize::MAX, token, ty.clone())
}

fn unsupported(method: &ExternalMethod) -> Trap {
    Error::Unsupported(format!("Lazy<T> overload {} {:?}", method.name, method.signature)).into()
}

impl Runtime {
    pub(super) fn lazy_value_call(
        &mut self,
        method: &ExternalMethod,
        args: &[Value],
    ) -> VmResult<Option<Value>> {
        let sig = &method.signature;
        if !method.owner.is_builtin()
            || self.base_type_name(&method.owner)? != "System.Lazy`1"
            || method.owner.generic_args.len() != 1
            || !sig.has_this
            || sig.explicit_this
            || sig.generic_arity != 0
            || sig.calling_convention != 0
            || sig.sentinel.is_some()
            || !method.method_args.is_empty()
            || args.len() != sig.params.len() + 1
        {
            return Err(unsupported(method));
        }
        let receiver = args[0].as_object()?;
        let _root = self.heap.root(receiver)?;
        let ty = method.owner.generic_args[0].clone();
        if self.value_type(&args[0])? != method.owner {
            return Err(unsupported(method));
        }
        match method.name.as_str() {
            ".ctor" if sig.return_type == TypeSig::Void && matches!(sig.params.len(), 1 | 2) => {
                let mut func = self.builtin_type("System.Func`1");
                func.generic_args.push(ty.clone());
                let resolve = |vm: &mut Self, param: &TypeSig| {
                    vm.resolve_sig(method.assembly, param, &method.owner.generic_args, &[])
                };
                if resolve(self, &sig.params[0])? != func {
                    return Err(unsupported(method));
                }
                if matches!(args[1], Value::Null) {
                    return Err(managed("System.ArgumentNullException", "valueFactory").into());
                }
                if !self.assignable(&args[1], &func)? {
                    return Err(unsupported(method));
                }
                let _factory = self.heap.root(args[1].as_object()?)?;
                let mode = match sig.params.get(1) {
                    None => EXECUTION_AND_PUBLICATION,
                    Some(TypeSig::Bool) => {
                        if args[2].as_i32()? == 0 { NO_LOCK } else { EXECUTION_AND_PUBLICATION }
                    }
                    Some(param) => {
                        let resolved = resolve(self, param)?;
                        if !resolved.is_builtin()
                            || self.base_type_name(&resolved)? != "System.Threading.LazyThreadSafetyMode"
                        {
                            return Err(unsupported(method));
                        }
                        args[2].as_i32()?
                    }
                };
                if !(NO_LOCK..=EXECUTION_AND_PUBLICATION).contains(&mode) {
                    return Err(managed("System.ArgumentOutOfRangeException", "mode").into());
                }
                let lock = if mode == EXECUTION_AND_PUBLICATION {
                    Value::Object(self.new_object(&TypeHandle::builtin(28))?)
                } else {
                    Value::Null
                };
                self.store_lazy_field(receiver, MODE, Value::I32(mode))?;
                self.store_lazy_field(receiver, FACTORY, args[1].clone())?;
                self.store_lazy_field(receiver, LOCK, lock)?;
                self.store_lazy_field(receiver, PAYLOAD, Value::Null)?;
                self.store_lazy_field(receiver, STATE, Value::I32(PENDING))?;
                Ok(None)
            }
            "get_Value" if sig.params.is_empty() && sig.return_type == TypeSig::Var(0) => {
                let lock = self.lazy_field(receiver, LOCK)?;
                if let Value::Object(lock) = lock {
                    self.monitor_acquire(lock, None)?;
                    let result = self.initialize_lazy(receiver, &ty);
                    self.monitor_exit(lock)?;
                    result.map(Some)
                } else {
                    self.initialize_lazy(receiver, &ty).map(Some)
                }
            }
            "get_IsValueCreated" if sig.params.is_empty() && sig.return_type == TypeSig::Bool => {
                let ready = self.lazy_field(receiver, STATE)?.as_i32()? == READY;
                Ok(Some(Value::I32(i32::from(ready))))
            }
            _ => Err(unsupported(method)),
        }
    }

    fn initialize_lazy(&mut self, receiver: ObjectRef, ty: &TypeHandle) -> VmResult<Value> {
        match self.lazy_field(receiver, STATE)?.as_i32()? {
            READY => return Ok(self.lazy_field(receiver, PAYLOAD)?),
            FAULTED => return Err(Trap::Exception(self.lazy_field(receiver, PAYLOAD)?.as_object()?)),
            INITIALIZING => {
                return Err(managed(
                    "System.InvalidOperationException",
                    "Lazy<T> value factory recursively accessed Value",
                ).into());
            }
            PENDING => (),
            _ => return Err(invalid("invalid Lazy<T> state").into()),
        }
        let factory = self.lazy_field(receiver, FACTORY)?;
        let publication_only = self.lazy_field(receiver, MODE)?.as_i32()? == PUBLICATION_ONLY;
        if !publication_only {
            self.store_lazy_field(receiver, STATE, Value::I32(INITIALIZING))?;
        }
        let outcome = self.with_exception_boundary(|vm| {
            let value = vm.async_invoke_delegate(factory, vec![])?
                .ok_or_else(|| invalid("Lazy<T> value factory returned void"))?;
            if !vm.assignable(&value, ty)? {
                return Err(invalid("Lazy<T> value factory result type").into());
            }
            Ok(value)
        });
        match outcome {
            Ok(value) => {
                if self.lazy_field(receiver, STATE)?.as_i32()? == READY {
                    return Ok(self.lazy_field(receiver, PAYLOAD)?);
                }
                self.store_lazy_field(receiver, PAYLOAD, value.clone())?;
                self.store_lazy_field(receiver, FACTORY, Value::Null)?;
                self.store_lazy_field(receiver, STATE, Value::I32(READY))?;
                Ok(value)
            }
            Err(error) if publication_only => Err(error),
            Err(error) => {
                let error = self.normalize_trap(error);
                if let Trap::Exception(exception) = error {
                    self.store_lazy_field(receiver, PAYLOAD, Value::Object(exception))?;
                    self.store_lazy_field(receiver, FACTORY, Value::Null)?;
                    self.store_lazy_field(receiver, STATE, Value::I32(FAULTED))?;
                } else {
                    self.store_lazy_field(receiver, STATE, Value::I32(PENDING))?;
                }
                Err(error)
            }
        }
    }

    fn lazy_field(&self, receiver: ObjectRef, token: u32) -> Result<Value> {
        let ObjectData::Instance { ty, fields } = self.heap.get(receiver)? else {
            return Err(invalid("Lazy<T> requires an instance"));
        };
        fields.get(&field(ty, token)).cloned()
            .ok_or_else(|| invalid("Lazy<T> is uninitialized"))
    }

    fn store_lazy_field(&mut self, receiver: ObjectRef, token: u32, value: Value) -> Result<()> {
        let ObjectData::Instance { ty, fields } = self.heap.get_mut(receiver)? else {
            return Err(invalid("Lazy<T> requires an instance"));
        };
        fields.insert(field(ty, token), value);
        Ok(())
    }
}

