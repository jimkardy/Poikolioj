import { useState } from 'react';
import { Pressable, StyleSheet, View } from 'react-native';

import { ThemedText } from '@/components/themed-text';

export type ControllerButtonId =
  | 'up'
  | 'down'
  | 'left'
  | 'right'
  | 'a'
  | 'b'
  | 'x'
  | 'y';

type ControllerPadProps = {
  onButtonPress?: (id: ControllerButtonId, pressed: boolean) => void;
};

const CONTROLLER_ACCENT = '#3c87f7';

export function ControllerPad({ onButtonPress }: ControllerPadProps) {
  const [pressedButtons, setPressedButtons] = useState<Record<string, boolean>>({});

  const setPressed = (id: string, isPressed: boolean) => {
    setPressedButtons((prev) => {
      const nextPressed = { ...prev };
      if (isPressed) {
        nextPressed[id] = true;
      } else {
        delete nextPressed[id];
      }
      return nextPressed;
    });
  };

  const handlePressIn = (id: ControllerButtonId) => () => {
    setPressed(id, true);
    onButtonPress?.(id, true);
  };

  const handlePressOut = (id: ControllerButtonId) => () => {
    setPressed(id, false);
    onButtonPress?.(id, false);
  };

  const isPressed = (id: string) => pressedButtons[id] === true;

  const dpadButtonStyle = (id: string) =>
    isPressed(id) ? styles.dpadButtonActive : styles.dpadButton;

  const faceButtonStyle = (id: string) =>
    isPressed(id) ? styles.faceButtonActive : styles.faceButton;

  return (
    <View style={styles.pad}>
      <View style={styles.cluster}>
        <View style={styles.dpad}>
          <Pressable
            style={dpadButtonStyle('up')}
            onPressIn={handlePressIn('up')}
            onPressOut={handlePressOut('up')}
            hitSlop={12}
          >
            <View style={styles.padButtonInner}>
              <ThemedText style={styles.padButtonText}>{'↑'}</ThemedText>
            </View>
          </Pressable>
          <Pressable
            style={dpadButtonStyle('down')}
            onPressIn={handlePressIn('down')}
            onPressOut={handlePressOut('down')}
            hitSlop={12}
          >
            <View style={styles.padButtonInner}>
              <ThemedText style={styles.padButtonText}>{'↓'}</ThemedText>
            </View>
          </Pressable>
          <Pressable
            style={dpadButtonStyle('left')}
            onPressIn={handlePressIn('left')}
            onPressOut={handlePressOut('left')}
            hitSlop={12}
          >
            <View style={styles.padButtonInner}>
              <ThemedText style={styles.padButtonText}>{'←'}</ThemedText>
            </View>
          </Pressable>
          <Pressable
            style={dpadButtonStyle('right')}
            onPressIn={handlePressIn('right')}
            onPressOut={handlePressOut('right')}
            hitSlop={12}
          >
            <View style={styles.padButtonInner}>
              <ThemedText style={styles.padButtonText}>{'→'}</ThemedText>
            </View>
          </Pressable>
          <View style={styles.dpadCenter} />
        </View>
      </View>
      <View style={styles.cluster}>
        <View style={styles.faceCluster}>
          <Pressable
            style={faceButtonStyle('a')}
            onPressIn={handlePressIn('a')}
            onPressOut={handlePressOut('a')}
            hitSlop={12}
          >
            <View style={styles.padButtonInner}>
              <ThemedText style={styles.padButtonText}>A</ThemedText>
            </View>
          </Pressable>
          <Pressable
            style={faceButtonStyle('b')}
            onPressIn={handlePressIn('b')}
            onPressOut={handlePressOut('b')}
            hitSlop={12}
          >
            <View style={styles.padButtonInner}>
              <ThemedText style={styles.padButtonText}>B</ThemedText>
            </View>
          </Pressable>
          <Pressable
            style={faceButtonStyle('x')}
            onPressIn={handlePressIn('x')}
            onPressOut={handlePressOut('x')}
            hitSlop={12}
          >
            <View style={styles.padButtonInner}>
              <ThemedText style={styles.padButtonText}>X</ThemedText>
            </View>
          </Pressable>
          <Pressable
            style={faceButtonStyle('y')}
            onPressIn={handlePressIn('y')}
            onPressOut={handlePressOut('y')}
            hitSlop={12}
          >
            <View style={styles.padButtonInner}>
              <ThemedText style={styles.padButtonText}>Y</ThemedText>
            </View>
          </Pressable>
        </View>
      </View>
    </View>
  );
}

const styles = StyleSheet.create({
  pad: {
    flex: 1,
    flexDirection: 'row',
    alignItems: 'center',
    justifyContent: 'center',
    gap: 12,
    padding: 12,
  },
  cluster: {
    alignItems: 'center',
    justifyContent: 'center',
  },
  dpad: {
    width: 160,
    height: 160,
    position: 'relative',
  },
  dpadButton: {
    position: 'absolute',
    top: 0,
    left: 60,
    width: 40,
    height: 40,
    borderRadius: 20,
    backgroundColor: '#16161a',
    borderWidth: 1,
    borderColor: '#2c2c30',
    alignItems: 'center',
    justifyContent: 'center',
  },
  dpadButtonActive: {
    position: 'absolute',
    top: 0,
    left: 60,
    width: 40,
    height: 40,
    borderRadius: 20,
    backgroundColor: CONTROLLER_ACCENT,
    borderColor: CONTROLLER_ACCENT,
    alignItems: 'center',
    justifyContent: 'center',
  },
  dpadCenter: {
    position: 'absolute',
    top: 56,
    left: 56,
    width: 48,
    height: 48,
    borderRadius: 24,
    backgroundColor: '#222227',
  },
  faceCluster: {
    width: 160,
    height: 160,
    position: 'relative',
  },
  faceButton: {
    position: 'absolute',
    width: 40,
    height: 40,
    borderRadius: 20,
    backgroundColor: '#16161a',
    borderWidth: 1,
    borderColor: '#2c2c30',
    alignItems: 'center',
    justifyContent: 'center',
  },
  faceButtonActive: {
    position: 'absolute',
    width: 40,
    height: 40,
    borderRadius: 20,
    backgroundColor: CONTROLLER_ACCENT,
    borderColor: CONTROLLER_ACCENT,
    alignItems: 'center',
    justifyContent: 'center',
  },
  padButtonInner: {
    position: 'absolute',
    top: 0,
    left: 0,
    right: 0,
    bottom: 0,
    alignItems: 'center',
    justifyContent: 'center',
  },
  padButtonText: {
    color: '#8e8e93',
    fontSize: 16,
    fontWeight: '700',
  },
});
