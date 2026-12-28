import type { ComponentProps } from "react";
import { Button } from "@/components/ui/button";
import { useFormContext } from "@/components/form/context";

export const Form = (props: Omit<ComponentProps<"form">, "onSubmit" | "noValidate">) => {
  const form = useFormContext();
  return (
    <form
      {...props}
      noValidate
      onSubmit={(e) => {
        e.preventDefault();
        void form.handleSubmit();
      }}
    />
  );
};

export const SubmitButton = ({ disabled, ...props }: ComponentProps<typeof Button>) => {
  const form = useFormContext();
  return (
    <form.Subscribe selector={(state) => state.isSubmitting}>
      {(isSubmitting) => <Button {...props} type="submit" disabled={disabled || isSubmitting} />}
    </form.Subscribe>
  );
};
