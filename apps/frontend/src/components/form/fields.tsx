import { useId, type ComponentProps, type ReactNode } from "react";
import { useSelector } from "@tanstack/react-form";
import { OptionSelect } from "@/components/OptionSelect";
import { ErrorText } from "@/components/ui/error-text";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { cn } from "@/lib/utils";
import { useFieldContext } from "@/components/form/context";

type ControlProps = "id" | "name" | "value" | "onChange" | "onBlur" | "type" | "children";

interface LabelProps {
  label: string;
  hideLabel?: boolean;
}

const isIssue = (error: unknown): error is { message: string } =>
  typeof error === "object" && error !== null && "message" in error;

const useControl = <T extends string>({ label, hideLabel }: LabelProps) => {
  const id = useId();
  const field = useFieldContext<T>();
  const error = useSelector(field.store, (state) => state.meta.errors.find(isIssue)?.message);
  const invalid = error !== undefined;
  const errorId = `${id}-error`;

  const control = {
    id,
    onBlur: field.handleBlur,
    "aria-label": hideLabel ? label : undefined,
    "aria-invalid": invalid,
    "aria-describedby": invalid ? errorId : undefined,
  };

  const wrap = (children: ReactNode, reservesError = true) => (
    <div>
      {!hideLabel && (
        <Label htmlFor={id} className="mb-2">
          {label}
        </Label>
      )}
      {children}
      <div className={cn(!hideLabel && reservesError && "mt-1 -mb-3 min-h-4.5")}>
        {invalid && (
          <p id={errorId} role="alert">
            <ErrorText>{error}</ErrorText>
          </p>
        )}
      </div>
    </div>
  );

  return { field, control, wrap };
};

type TextFieldProps = LabelProps & Omit<ComponentProps<typeof Input>, ControlProps>;

const InputField = ({
  label,
  hideLabel,
  ...props
}: TextFieldProps & { type?: "password" | "number" }) => {
  const { field, control, wrap } = useControl<string>({ label, hideLabel });
  return wrap(
    <Input
      {...props}
      {...control}
      name={field.name}
      value={field.state.value}
      onChange={(e) => field.handleChange(e.target.value)}
    />,
  );
};

export const TextField = (props: TextFieldProps) => <InputField {...props} />;

export const VerbatimField = (props: TextFieldProps) => (
  <InputField autoCapitalize="none" autoCorrect="off" spellCheck={false} {...props} />
);

export const PasswordField = (
  props: TextFieldProps & { autoComplete: "current-password" | "new-password" },
) => <InputField {...props} type="password" />;

export const NumberField = (props: TextFieldProps) => (
  <InputField {...props} type="number" inputMode="numeric" />
);

interface SelectFieldProps<T extends string> extends LabelProps {
  options: readonly { value: T; label: string }[];
}

export const SelectField = <T extends string>({
  label,
  hideLabel,
  options,
}: SelectFieldProps<T>) => {
  const { field, control, wrap } = useControl<T>({ label, hideLabel });
  return wrap(
    <OptionSelect
      {...control}
      value={field.state.value}
      options={options}
      onValueChange={(value) => field.handleChange(() => value)}
    />,
    false,
  );
};
