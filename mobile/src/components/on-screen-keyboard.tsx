import { Pressable, StyleSheet, View } from 'react-native';

import { ThemedText } from '@/components/themed-text';

const KEYBOARD_ROWS = ['QWERTYUIOP', 'ASDFGHJKL', 'ZXCVBNM'];

type OnScreenKeyboardProps = {
  value: string;
  onChange: (value: string) => void;
};

export function OnScreenKeyboard({ value, onChange }: OnScreenKeyboardProps) {
  const handleKeyPress = (char: string) => () => onChange(`${value}${char}`);

  const handleBackspacePress = () => onChange(value.slice(0, -1));

  const handleSpacePress = () => onChange(`${value} `);

  return (
    <View style={styles.keyboard}>
      {KEYBOARD_ROWS.map((row) => (
        <View key={row} style={styles.keyboardRow}>
          {row.split('').map((char) => (
            <Pressable key={char} style={styles.key} onPress={handleKeyPress(char)} hitSlop={4}>
              <ThemedText style={styles.keyText}>{char}</ThemedText>
            </Pressable>
          ))}
        </View>
      ))}
      <View style={styles.keyboardRow}>
        <Pressable style={styles.key} onPress={handleBackspacePress} hitSlop={4}>
          <ThemedText style={styles.keyText}>{'⌫'}</ThemedText>
        </Pressable>
        <Pressable style={styles.spaceKey} onPress={handleSpacePress} hitSlop={4} />
      </View>
    </View>
  );
}

const styles = StyleSheet.create({
  keyboard: {
    flex: 1,
    flexDirection: 'column',
    justifyContent: 'flex-end',
    padding: 8,
    gap: 4,
  },
  keyboardRow: {
    flexDirection: 'row',
    gap: 4,
    marginBottom: 4,
  },
  key: {
    flex: 1,
    height: 44,
    borderRadius: 6,
    backgroundColor: '#1c1c1e',
    borderWidth: 1,
    borderColor: '#2c2c30',
    alignItems: 'center',
    justifyContent: 'center',
  },
  spaceKey: {
    flex: 3,
    height: 44,
    borderRadius: 6,
    backgroundColor: '#1c1c1e',
    borderWidth: 1,
    borderColor: '#2c2c30',
    alignItems: 'center',
    justifyContent: 'center',
  },
  keyText: {
    color: '#ffffff',
    fontSize: 14,
    fontWeight: '600',
  },
});
