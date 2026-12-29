import unittest
from keymap_inventory import project_inventory


class InventoryTests(unittest.TestCase):
    def project(self, actions, keys=None, layers=2, max_macros=3):
        return project_inventory(actions, keys if keys is not None else [{"row":0,"col":0},{"row":0,"col":2}],
                                 1,3,layers,max_macros,256)

    def test_counts_exact_physical_only(self):
        v=self.project(["No",{"Single":{"TriggerMacro":2}},"Transparent",{"Single":"No"},"No",{"NewAction":"No"}])
        self.assertEqual(v["layers"][0]["counts"],{"no":1,"transparent":1,"assigned":0,"unknown":0})
        self.assertEqual(v["layers"][1]["counts"],{"no":0,"transparent":0,"assigned":1,"unknown":1})
        self.assertEqual(v["macro_capacity"]["directly_referenced_slots"],[])
        self.assertIsNone(v["free_layers"])
        self.assertFalse(v["macro_capacity"]["contents_read"])

    def test_direct_children_and_roles(self):
        v=self.project([{"TapHold":[{"TriggerMacro":1},{"LayerOn":1},255]}, "No", {"Sticky":[{"LayerOnWithModifier":[1,"IGNORE"]},0]}, 
                        {"Tap":{"DefaultLayer":0}}, "No", {"Single":{"PersistentDefaultLayer":0}}])
        self.assertEqual(v["directly_referenced_layers"],[0,1])
        self.assertEqual(v["macro_capacity"]["directly_referenced_slots"],[1])
        self.assertEqual(v["layers"][0]["direct_references"],[
            {"target":"layer","action":"LayerOn","index":1,"role":"TapHold.hold","occurrences":1},
            {"target":"layer","action":"LayerOnWithModifier","index":1,"role":"Sticky","occurrences":1},
            {"target":"macro","action":"TriggerMacro","index":1,"role":"TapHold.tap","occurrences":1}])
        self.assertNotIn("IGNORE",str(v))
        self.assertIsNone(v["macro_capacity"]["occupancy"])
        self.assertIsNone(v["macro_capacity"]["remaining_bytes"])

    def test_indirect_and_invalid_refs_do_not_invent_targets(self):
        v=self.project([{"Single":"TriLayerLower"},"No",{"Morse":3},
            {"Single":{"TriggerMacro":3}}, "No", {"Single":{"LayerOff":True}}])
        self.assertEqual(v["layers"][0]["builtin_tri_layer_actions"],1)
        self.assertEqual(v["layers"][0]["unresolved_indirect_bindings"],1)
        self.assertEqual(v["layers"][1]["invalid_references"],2)
        self.assertEqual(v["directly_referenced_layers"],[])
        self.assertEqual(v["macro_capacity"]["directly_referenced_slots"],[])

    def test_malformed_composite_not_assigned(self):
        v=self.project([{"TapHold":[{"TriggerMacro":1},{"LayerOn":1},False]},"No",{"Sticky":[{},256]}, 
                        "Transparent","No",{"Morse":"1"}])
        self.assertEqual(v["layers"][0]["counts"]["unknown"],2)
        self.assertEqual(v["layers"][1]["counts"]["unknown"],1)

    def test_reserved_macro_slots_not_assumed_empty(self):
        v=self.project(["No"]*6,max_macros=0)
        self.assertEqual(v["macro_capacity"]["declared_slots"],0)
        self.assertIsNone(v["macro_capacity"]["occupancy"])

    def test_incomplete_bad_duplicate_and_bool_positions_fail_closed(self):
        for args in (
            (["No"],None,2,3),
            (["No"]*6,[{"row":0,"col":0},{"row":0,"col":0}],2,3),
            (["No"]*6,[{"row":0,"col":True}],2,3),
            (["No"]*6,None,False,3),
            (["No"]*6,None,2,False),
        ):
            with self.subTest(args=args),self.assertRaises(ValueError):
                self.project(*args)


if __name__=="__main__":
    unittest.main()
