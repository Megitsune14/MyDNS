import { createFormHook } from "@tanstack/react-form";
import { fieldContext, formContext } from "@/components/form/context";
import {
  VerbatimField,
  NumberField,
  PasswordField,
  SelectField,
  TextField,
} from "@/components/form/fields";
import { Form, SubmitButton } from "@/components/form/form";

export const { useAppForm } = createFormHook({
  fieldContext,
  formContext,
  fieldComponents: { TextField, VerbatimField, PasswordField, NumberField, SelectField },
  formComponents: { Form, SubmitButton },
});
