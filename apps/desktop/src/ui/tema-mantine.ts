import { Combobox, createTheme, Menu, Popover, Switch, type MantineTransition } from "@mantine/core";

// O ponto de onde o popup cresce vem de `data-position`, em componentes.css.
const crescer: MantineTransition = {
  in: { opacity: 1, transform: "scale(1)" },
  out: { opacity: 0, transform: "scale(0.94)" },
  transitionProperty: "opacity, transform",
};
const transitionProps = { transition: crescer, duration: 140, exitDuration: 90, timingFunction: "cubic-bezier(0.215, 0.61, 0.355, 1)" };

export const temaMantine = createTheme({
  respectReducedMotion: true,
  components: {
    Menu: Menu.extend({ defaultProps: { transitionProps } }),
    Popover: Popover.extend({ defaultProps: { transitionProps } }),
    Combobox: Combobox.extend({ defaultProps: { transitionProps } }),
    Switch: Switch.extend({ defaultProps: { withThumbIndicator: false } }),
  },
});
